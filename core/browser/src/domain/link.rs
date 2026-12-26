//! The link policy: where a clicked `href` leads.

use network::{NetworkError, Url};

/// Where a clicked `href` leads. A bare `#section` is a place in the document
/// at `shown`, whatever `<base href>` says; anything else resolves against
/// `base`.
///
/// # Errors
///
/// [`NetworkError::InvalidUrl`] when `href` does not resolve.
pub fn resolve_link(shown: &Url, base: &Url, href: &str) -> Result<Url, NetworkError> {
    if href.starts_with('#') {
        return shown.join(href);
    }
    base.join(href)
}

#[cfg(test)]
mod tests {
    use network::Url;

    use super::resolve_link;

    fn resolved(href: &str) -> String {
        let shown = Url::parse("https://example.com/page.html#old").unwrap();
        let base = Url::parse("https://cdn.example/app/index.html").unwrap();
        resolve_link(&shown, &base, href).unwrap().to_text()
    }

    #[test]
    fn a_fragment_only_href_is_a_place_in_the_shown_document() {
        assert_eq!(resolved("#top"), "https://example.com/page.html#top");
    }

    #[test]
    fn a_relative_href_resolves_against_the_base() {
        assert_eq!(
            resolved("docs.html#a"),
            "https://cdn.example/app/docs.html#a"
        );
    }

    #[test]
    fn an_unresolvable_href_is_an_error_not_a_navigation() {
        let shown = Url::parse("https://example.com/").unwrap();
        assert!(resolve_link(&shown, &shown, "http://").is_err());
    }
}
