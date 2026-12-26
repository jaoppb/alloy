//! What a [`FetchRequest`] means over HTTP: the one place a request variant
//! maps to how it is fetched, and a response maps to a [`FetchPayload`].
//!
//! Every request, document (in `document`) or subresource, goes through [`HttpFetcher::send`]:
//! [`HttpTransport::execute`] takes the policy and consults it for every hop
//! before opening a socket (`PRD-009` §3.3), so a denial costs no connection. Runs wherever the executor runs it — a worker thread in
//! production, the caller's own thread in a deterministic test.

use browser::{
    DecodedPicture, FetchPayload, FetchRequest, FetchResult, NavigationId, ResponseHeaders,
    SubresourceRequest,
};
use network::{HttpRequest, HttpResponse, HttpTransport, RequestPolicy, StatusCode, Url};

use crate::application::ports::ImageDecoder;
use crate::error::AlloyError;

/// Fetches over one transport, under one policy, decoding images with one
/// decoder.
pub struct HttpFetcher<T, P, D> {
    transport: T,
    policy: P,
    decoder: D,
}

impl<T: HttpTransport, P: RequestPolicy, D: ImageDecoder> HttpFetcher<T, P, D> {
    /// A fetcher over `transport`, `policy` and `decoder`.
    pub const fn new(transport: T, policy: P, decoder: D) -> Self {
        Self {
            transport,
            policy,
            decoder,
        }
    }

    /// Fetches `request` for `navigation`. A failure is already a message for
    /// the error page; the cause stays in [`AlloyError`] and the log. The
    /// response's headers travel with it, for the page cache.
    pub fn fetch(&self, request: &FetchRequest, navigation: NavigationId) -> FetchResult {
        let mut headers = ResponseHeaders::default();
        let payload = self.payload(request, &mut headers);
        FetchResult::new(navigation, payload).with_headers(headers)
    }

    fn payload(&self, request: &FetchRequest, headers: &mut ResponseHeaders) -> FetchPayload {
        match request {
            FetchRequest::Document(document) => {
                FetchPayload::Document(self.fetch_document(document, headers).map_err(Into::into))
            }
            FetchRequest::Subresource(SubresourceRequest::Stylesheet(stylesheet)) => {
                let text = self.fetch_stylesheet_text(stylesheet.url(), headers);
                FetchPayload::Stylesheet(stylesheet.clone(), text.map_err(Into::into))
            }
            FetchRequest::Subresource(SubresourceRequest::Image(image)) => {
                let picture = self.fetch_image(image.url(), headers);
                FetchPayload::Image(image.id(), picture.map_err(Into::into))
            }
        }
    }

    /// Sends `requested` over the transport, which puts every redirect hop to
    /// the policy, and rejects a non-`2xx` answer: a fetch that redirected to
    /// an error page still "succeeds" at the transport layer, and an HTML
    /// 404/500 body must never reach a parser as if it were the resource.
    fn send(&self, requested: &HttpRequest) -> Result<HttpResponse, AlloyError> {
        let response = self.transport.execute(requested, &self.policy)?;
        ensure_success(final_url(&response, requested.url()), response.status())?;
        Ok(response)
    }

    fn fetch_stylesheet_text(
        &self,
        url: &Url,
        headers: &mut ResponseHeaders,
    ) -> Result<String, AlloyError> {
        let response = self.send(&HttpRequest::get(url.clone()))?;
        *headers = headers_of(&response);
        let body = response
            .body()
            .as_str()
            .ok_or_else(|| AlloyError::NonTextualStylesheet {
                url: url.to_string(),
            })?
            .to_owned();
        tracing::debug!(
            %url,
            status = response.status().code(),
            answered_from = %final_url(&response, url),
            bytes = body.len(),
            "stylesheet fetched"
        );
        Ok(body)
    }

    /// Decodes and hashes the picture here, on the fetch worker (#480).
    fn fetch_image(
        &self,
        url: &Url,
        headers: &mut ResponseHeaders,
    ) -> Result<DecodedPicture, AlloyError> {
        let response = self.send(&HttpRequest::get(url.clone()))?;
        *headers = headers_of(&response);
        let frame = self.decoder.decode(response.body().as_bytes())?;
        Ok(frame.into())
    }
}

fn headers_of(response: &HttpResponse) -> ResponseHeaders {
    ResponseHeaders::new(response.headers().clone())
}

/// Where `response` came from; `requested` for a transport that does not say.
fn final_url<'a>(response: &'a HttpResponse, requested: &'a Url) -> &'a Url {
    response.url().unwrap_or(requested)
}

/// Rejects a non-`2xx` status with a typed [`AlloyError::HttpStatus`].
fn ensure_success(url: &Url, status: StatusCode) -> Result<(), AlloyError> {
    if status.is_success() {
        return Ok(());
    }
    Err(AlloyError::HttpStatus {
        url: url.to_string(),
        status: status.code(),
    })
}

mod document;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use browser::ResponseHeaders;
    use network::{
        AllowAllPolicy, Body, HeaderMap, HeaderName, HeaderValue, Hop, HttpRequest, HttpResponse,
        MockTransport, NetworkError, PolicyVerdict, RequestPolicy, StatusCode, Url,
    };

    use super::HttpFetcher;
    use crate::error::AlloyError;
    use crate::infrastructure::PngImageDecoder;

    #[test]
    fn a_non_2xx_stylesheet_status_is_a_typed_error_not_an_empty_body() {
        let sheet_url = Url::parse("http://example.com/missing.css").unwrap();
        let not_found = HttpResponse::new(
            StatusCode::NOT_FOUND,
            HeaderMap::new(),
            Body::from_text("<!doctype html><title>404</title>"),
        );
        let transport = MockTransport::new().with_response(sheet_url.clone(), not_found);
        let fetcher = HttpFetcher::new(transport, AllowAllPolicy::new(), PngImageDecoder);

        let result = fetcher.fetch_stylesheet_text(&sheet_url, &mut ResponseHeaders::default());

        assert!(
            matches!(result, Err(AlloyError::HttpStatus { status: 404, .. })),
            "a 404 error page must not reach the CSS parser as a stylesheet"
        );
    }

    #[test]
    fn a_non_utf8_stylesheet_is_a_typed_error_not_an_empty_sheet() {
        let sheet_url = Url::parse("http://example.com/binary.css").unwrap();
        let binary = HttpResponse::new(
            StatusCode::OK,
            HeaderMap::new(),
            Body::from_bytes(vec![0xFF, 0xFE, 0x00, 0x9C]),
        );
        let transport = MockTransport::new().with_response(sheet_url.clone(), binary);
        let fetcher = HttpFetcher::new(transport, AllowAllPolicy::new(), PngImageDecoder);

        let result = fetcher.fetch_stylesheet_text(&sheet_url, &mut ResponseHeaders::default());

        assert!(
            matches!(result, Err(AlloyError::NonTextualStylesheet { .. })),
            "got {result:?}"
        );
    }

    struct DenyAll;

    impl RequestPolicy for DenyAll {
        fn decide(
            &self,
            _request: &HttpRequest,
            _hop: &Hop,
        ) -> Result<PolicyVerdict, NetworkError> {
            Ok(PolicyVerdict::deny("blocked"))
        }
    }

    #[test]
    fn a_policy_denial_stops_a_subresource_before_the_transport() {
        let sheet_url = Url::parse("http://example.com/a.css").unwrap();
        let transport = MockTransport::new().with_response(
            sheet_url.clone(),
            HttpResponse::new(StatusCode::OK, HeaderMap::new(), Body::from_text("p {}")),
        );
        let fetcher = HttpFetcher::new(transport, DenyAll, PngImageDecoder);

        let result = fetcher.fetch_stylesheet_text(&sheet_url, &mut ResponseHeaders::default());

        assert!(
            matches!(
                result,
                Err(AlloyError::Network(NetworkError::PolicyDenied { .. }))
            ),
            "got {result:?}"
        );
    }

    #[test]
    fn a_status_error_names_the_url_that_answered_not_the_one_asked_for() {
        let asked = Url::parse("http://example.com/old.css").unwrap();
        let mut headers = HeaderMap::new();
        headers.set(
            HeaderName::location(),
            HeaderValue::from_text("/new.css").unwrap(),
        );
        let moved = HttpResponse::new(StatusCode::new(302).unwrap(), headers, Body::empty());
        let answered = Url::parse("http://example.com/new.css").unwrap();
        let missing = HttpResponse::new(StatusCode::NOT_FOUND, HeaderMap::new(), Body::empty());
        let transport = MockTransport::new()
            .with_response(asked.clone(), moved)
            .with_response(answered, missing);
        let fetcher = HttpFetcher::new(transport, AllowAllPolicy::new(), PngImageDecoder);

        let result = fetcher.fetch_stylesheet_text(&asked, &mut ResponseHeaders::default());

        assert!(
            matches!(&result, Err(AlloyError::HttpStatus { url, .. }) if url.ends_with("/new.css")),
            "got {result:?}"
        );
    }
}
