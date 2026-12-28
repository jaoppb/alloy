//! [`UiEffect`] — what handling input asks the executor to do.

use clipboard::ClipboardText;
use graphics::Au;
use network::{NetworkError, Url};
use region::{RegionId, ScrollAxis};

use crate::domain::omnibox::{CutRequest, EditTicket};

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
    /// Put one axis of the page at an offset, as a scrollbar does.
    ScrollTo {
        axis: ScrollAxis,
        offset: Au,
    },
    ScrollToTop,
    ScrollToBottom,
    /// Go to the page before in the session history.
    GoBack,
    GoForward,
    /// Fetch the page shown again.
    Reload,
    /// Stop loading the page.
    Stop,
    /// Read the clipboard; the answer comes back through `UiController::paste`
    /// with this ticket.
    RequestPaste(EditTicket),
    /// Undo the last edit: the application's history hands it back through
    /// `UiController::revert`.
    Undo,
    /// Make the last undone edit again, through `UiController::reapply`.
    Redo,
    /// Put the text on the clipboard.
    Copy(ClipboardText),
    /// Put the text on the clipboard; once it was taken, hand the request back
    /// to `UiController::finish_cut`. On Wayland the library cannot say that
    /// the text was not taken, so there the removal is not guaranteed to be
    /// safe (`ADR-0033`, #514).
    Cut(CutRequest),
}
