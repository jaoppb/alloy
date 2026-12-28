//! What a pointer landed on.

use region::RegionId;

use crate::domain::navigation::NavigationButton;

/// The interactive target hit by a pointer event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiHitTarget {
    /// The omnibox input field was clicked.
    Omnibox,
    /// A back, forward or reload button, disabled or not.
    Button(NavigationButton),
    /// The chrome top bar background was clicked.
    Chrome,
    /// A hyperlink within the web page was clicked.
    PageLink(RegionId),
    /// The page content area (outside of links) was clicked.
    PageContent,
    /// A scrollbar strip or the corner between the two.
    Scrollbar,
}
