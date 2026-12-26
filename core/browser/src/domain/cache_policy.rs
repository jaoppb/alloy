//! What the page cache keeps, as a port and its default (#500).

use std::time::Duration;

use crate::domain::ResponseHeaders;

/// Whether what a response brought may stay in a kept page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retention {
    Keep,
    Discard,
}

/// What happens when the user goes back or forward to a kept page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Return {
    Restore,
    /// The kept page is dropped and the document is fetched.
    Fetch,
}

/// Decides what is kept, dropped or requested again.
pub trait CachePolicy {
    /// Whether the page this document response brought may be kept at all.
    fn document(&self, response: &ResponseHeaders) -> Retention;

    /// Whether a style sheet or image stays in the kept page; a discarded one
    /// is requested again on return.
    fn subresource(&self, response: &ResponseHeaders) -> Retention;

    /// Asked on return, `away` being the time since the page was left.
    fn on_return(&self, away: Duration) -> Return;
}

/// `Cache-Control: no-store` is not kept, and a kept page does not expire.
#[derive(Clone, Copy, Debug, Default)]
pub struct DefaultCachePolicy;

impl CachePolicy for DefaultCachePolicy {
    fn document(&self, response: &ResponseHeaders) -> Retention {
        retention(response)
    }

    fn subresource(&self, response: &ResponseHeaders) -> Retention {
        retention(response)
    }

    fn on_return(&self, _away: Duration) -> Return {
        Return::Restore
    }
}

fn retention(response: &ResponseHeaders) -> Retention {
    if response.cache_control_has("no-store") {
        return Retention::Discard;
    }
    Retention::Keep
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use network::{HeaderMap, HeaderName, HeaderValue};

    use super::{CachePolicy, DefaultCachePolicy, Retention};
    use crate::domain::ResponseHeaders;

    fn cache_control(value: &str) -> ResponseHeaders {
        let mut headers = HeaderMap::new();
        headers.set(
            HeaderName::new("Cache-Control").unwrap(),
            HeaderValue::from_text(value).unwrap(),
        );
        ResponseHeaders::new(headers)
    }

    #[test]
    fn only_no_store_is_discarded() {
        let kept = ["no-cache", "max-age=0", "private", "no-storey"];
        let discarded = ["no-store", "private, No-Store", "max-age=60,no-store"];

        for value in kept {
            let answer = DefaultCachePolicy.document(&cache_control(value));
            assert_eq!(answer, Retention::Keep, "{value}");
        }
        for value in discarded {
            let answer = DefaultCachePolicy.subresource(&cache_control(value));
            assert_eq!(answer, Retention::Discard, "{value}");
        }
    }

    #[test]
    fn debugging_headers_prints_no_value() {
        let printed = format!("{:?}", cache_control("secret-token"));

        assert!(!printed.contains("secret"), "{printed}");
    }
}
