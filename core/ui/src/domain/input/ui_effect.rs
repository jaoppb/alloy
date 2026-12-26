//! [`UiEffect`] — what handling input asks the executor to do.

use graphics::Au;
use network::{NetworkError, Url};
use region::RegionId;

/// The effect of one input on the chrome. `core/ui` mutates nothing outside
/// itself: `alloy`'s executor carries these out (`ADR-0026`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiEffect {
    /// Nothing changed.
    None,
    /// The chrome changed and must be painted again.
    ChromeDamaged,
    /// The user submitted an address or search to navigate to.
    Navigate(Url),
    /// The submitted text is not an address the engine accepts. The omnibox
    /// keeps focus and is marked invalid; the cause never repeats the text.
    SubmitRejected(NetworkError),
    /// The user activated a link; the browser owns what it points at.
    FollowLink(RegionId),
    /// Scroll the page by a distance, positive further right and down.
    ScrollBy {
        x: Au,
        y: Au,
    },
    ScrollToTop,
    ScrollToBottom,
    /// Go to the page before in the session history.
    GoBack,
    GoForward,
    /// Fetch the page shown again.
    Reload,
}
