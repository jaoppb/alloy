//! What a start restores and opens (#501).

use std::ffi::OsStr;

use browser::SessionHistory;
use network::Url;

/// The environment variable that turns saved history off.
pub const HISTORY_VARIABLE: &str = "ALLOY_HISTORY";

/// Whether this run reads and writes the saved history.
///
/// `setting` is the value
/// of [`HISTORY_VARIABLE`]; unset, empty and `on` leave it on, and anything
/// else turns it off, so that a misspelt `off` records nothing.
#[must_use]
pub fn history_wanted(no_history: bool, setting: Option<&OsStr>) -> bool {
    let on = setting.is_none_or(|value| value.is_empty() || value.eq_ignore_ascii_case("on"));
    on && !no_history
}

/// What `alloy` does with its window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start {
    /// Opens the address given, after the saved entry shown.
    Address(Url),
    /// Opens the saved entry shown.
    Saved,
    /// Opens no window.
    Help,
}

impl Start {
    /// The start for the address on the command line, if any, over the saved
    /// history. After a session that did not end normally the saved page is not
    /// opened unasked: it may be what ended it.
    #[must_use]
    pub fn of(address: Option<Url>, saved: &SessionHistory, crashed: bool) -> Self {
        if let Some(address) = address {
            return Self::Address(address);
        }
        if saved.current().is_none() {
            return Self::Help;
        }
        if crashed {
            tracing::warn!(
                "the last session did not end normally, so its page is not opened; \
                 start with an address, and Back reaches the saved pages"
            );
            return Self::Help;
        }
        Self::Saved
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::ffi::OsStr;

    use browser::{SavedHistories, SessionHistory};
    use network::Url;

    use super::{Start, history_wanted};

    fn one_page() -> SessionHistory {
        let text = "alloy-history 1\nactive 0\nhistory 0\n\
                    entry 1 - -\thttp://a.test/\t\nend\n";
        let saved = SavedHistories::decode(text.as_bytes()).unwrap();
        saved.active().unwrap().clone()
    }

    #[test]
    fn saved_history_is_on_until_the_flag_or_the_variable_says_otherwise() {
        let wanted = |value: &str| history_wanted(false, Some(OsStr::new(value)));

        assert!(history_wanted(false, None));
        assert!(wanted("") && wanted("on") && wanted("ON"));
        assert!(!wanted("off") && !wanted("0") && !wanted("of"));
        assert!(!history_wanted(true, None));
    }

    #[test]
    fn an_address_is_opened_whatever_was_saved() {
        let address = Url::parse("http://b.test/").unwrap();

        let start = Start::of(Some(address.clone()), &one_page(), true);

        assert_eq!(start, Start::Address(address));
    }

    #[test]
    fn without_an_address_the_saved_page_is_opened_unless_the_last_run_crashed() {
        assert_eq!(Start::of(None, &one_page(), false), Start::Saved);
        assert_eq!(Start::of(None, &one_page(), true), Start::Help);
        assert_eq!(
            Start::of(None, &SessionHistory::default(), false),
            Start::Help
        );
    }
}
