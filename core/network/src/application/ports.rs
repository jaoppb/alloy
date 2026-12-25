//! The replaceable ports of `PRD-009`: [`HttpTransport`] (mechanism) and
//! [`RequestPolicy`] (policy).
//!
//! Both are object-safe and `Send + Sync`: every method speaks only this
//! crate's own types, so `&dyn` handles work directly and `ADR-0011` item 2 is
//! satisfied without a companion trait — the same shape as `graphics`'s
//! `RenderBackend` and `css`'s `CascadeResolver`. **No `rustls`, `TcpStream` or
//! `webpki` type appears in any signature here**; those names exist only inside
//! [`infrastructure`](crate::infrastructure).
//!
//! ## Why the traits are synchronous (`ADR-0019`)
//!
//! The window event loop owns the main thread and there is no async runtime in
//! this workspace. A consumer runs [`HttpTransport::execute`] on a worker of a
//! `std::thread` pool and receives the [`HttpResponse`] back over
//! `std::sync::mpsc` as one more event the loop drains
//! (`docs/adr/0019-single-event-loop-owns-the-main-thread.md`). That is a
//! contract item, not a convention: an implementation may block, and a caller
//! must assume it will.
//!
//! ## Policy runs before mechanism
//!
//! [`RequestPolicy::decide`] is consulted **before** any socket is opened, for
//! the first request and for every redirect hop, so a [`PolicyVerdict::Deny`]
//! costs no connection and leaks no DNS query. This is the seam the scriptable
//! network policy of Phase M plugs into.

use crate::domain::error::NetworkError;
use crate::domain::request::HttpRequest;
use crate::domain::response::HttpResponse;
use crate::domain::url::Url;

/// Performs one HTTP exchange.
///
/// Implementations must be **total**: a hostile or broken peer produces a typed
/// [`NetworkError`] carrying the [`ProtocolPhase`] it failed in — never a
/// panic, and never an unbounded wait. Every socket read and write is under a
/// timeout bounded by the exchange's total deadline.
///
/// [`ProtocolPhase`]: crate::domain::phase::ProtocolPhase
pub trait HttpTransport: Send + Sync {
    /// Send `request` and read the response back, following redirects and
    /// decoding the body.
    ///
    /// Every hop, the first request included, is put to `policy` before
    /// anything is resolved or connected for it, and what is sent is what the
    /// verdict says ([`PolicyVerdict::into_request`]). A rewritten request is
    /// not judged again. The response reports the URL it came from
    /// ([`HttpResponse::url`]).
    fn execute(
        &self,
        request: &HttpRequest,
        policy: &dyn RequestPolicy,
    ) -> Result<HttpResponse, NetworkError>;
}

/// Decides whether a request may be made at all, and in what form.
///
/// Pure and cheap: it opens nothing and blocks on nothing. A policy that needs
/// I/O to decide belongs on the other side of the seam.
pub trait RequestPolicy: Send + Sync {
    /// Judge `request`, which is about to be sent as `hop` says.
    fn decide(&self, request: &HttpRequest, hop: &Hop) -> Result<PolicyVerdict, NetworkError>;
}

/// Where a request stands in its redirect chain.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Hop {
    /// The request the caller handed to [`HttpTransport::execute`].
    First,
    /// A redirect the transport is about to follow.
    Redirect {
        /// The URL that answered with the redirect.
        from: Url,
    },
}

/// What a [`RequestPolicy`] decided.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PolicyVerdict {
    /// Send the request as it stands.
    Allow,
    /// Send this request instead — an upgrade to `https`, a proxy rewrite, a
    /// stripped header. It is sent with exactly the headers it carries,
    /// `Authorization` and `Cookie` included, even to another origin.
    Rewrite(HttpRequest),
    /// Send nothing. The caller turns this into
    /// [`NetworkError::PolicyDenied`].
    Deny {
        /// Why, in the policy author's words. Shown to the user and logged.
        reason: String,
    },
}

impl PolicyVerdict {
    /// A denial with a reason.
    #[must_use]
    pub fn deny(reason: impl Into<String>) -> Self {
        Self::Deny {
            reason: reason.into(),
        }
    }

    /// The request to send: `original` as it stands, the rewritten one, or the
    /// denial as the [`NetworkError::PolicyDenied`] the caller reports.
    ///
    /// # Errors
    ///
    /// [`NetworkError::PolicyDenied`] for a [`PolicyVerdict::Deny`], carrying its
    /// reason and the URL of `original`.
    pub fn into_request(self, original: HttpRequest) -> Result<HttpRequest, NetworkError> {
        match self {
            Self::Allow => Ok(original),
            Self::Rewrite(rewritten) => Ok(rewritten),
            Self::Deny { reason } => {
                Err(NetworkError::policy_denied(original.url().clone(), reason))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PolicyVerdict;
    use crate::domain::error::NetworkError;
    use crate::domain::request::HttpRequest;
    use crate::domain::url::Url;

    fn request(path: &str) -> HttpRequest {
        HttpRequest::get(Url::parse(&format!("http://example.com/{path}")).expect("a valid URL"))
    }

    #[test]
    fn allow_sends_the_original() {
        let original = request("a");

        assert_eq!(
            PolicyVerdict::Allow.into_request(original.clone()),
            Ok(original)
        );
    }

    #[test]
    fn rewrite_sends_the_rewritten_request() {
        let rewritten = request("b");

        let sent = PolicyVerdict::Rewrite(rewritten.clone()).into_request(request("a"));

        assert_eq!(sent, Ok(rewritten));
    }

    #[test]
    fn deny_is_a_policy_denied_error_naming_the_url_and_the_reason() {
        let sent = PolicyVerdict::deny("blocked").into_request(request("a"));

        let error = sent.expect_err("a denial sends nothing");
        assert_eq!(
            error,
            NetworkError::policy_denied(request("a").url().clone(), "blocked")
        );
        assert_eq!(
            error.to_string(),
            "dns phase: request for http://example.com/a denied by policy — blocked"
        );
    }
}
