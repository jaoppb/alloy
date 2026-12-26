//! # `ui` — the browser chrome as a widget domain
//!
//! The render tree and its hit testing, the theme, and the omnibox (state,
//! controller, painter, classifier). A sibling of `core/browser`
//! (`ADR-0026`): neither depends on the other. The chrome sees the page only
//! through opaque [`region::ContentRegion`]s and never an `href`; it returns
//! effects ([`UiEffect`]) and `alloy`'s executor mediates.
//!
//! ## Layout (`ADR-0010` §1)
//!
//! - [`domain`] — render tree, theme, omnibox state and classifier, the keymap and resolved
//!   input, typed errors.
//! - [`application`] — the input router, the chrome controller, the omnibox controller and painter.

#![forbid(unsafe_code)]

pub mod application;
pub mod domain;

pub use application::input::{InputRouter, UiController};
pub use application::navigation::paint_navigation;
pub use application::omnibox::{
    BarLayout, OmniboxController, OmniboxPainter, compute_cursor_offset, paint_omnibox,
    paint_omnibox_with_theme,
};
pub use application::scrollbar::{paint_scrollbar_corner, paint_scrollbar_strip};
pub use domain::error::UiError;
pub use domain::input::{
    ActionName, BrowserCommand, ChordKey, ChordText, ChordWord, FocusTarget, HOLD_TICK, KeyChord,
    Keymap, KeymapBinding, KeymapError, PointerCapture, PointerGesture, PointerPhase, UiEffect,
    UiEffects, UiInput,
};
pub use domain::navigation::{
    ButtonAction, ButtonHighlight, NavigationButton, NavigationFacts, NavigationTheme,
};
pub use domain::omnibox::{
    CursorPosition, CutRequest, EditGate, EditJournal, EditKey, EditTicket, GapBuffer, Motion,
    OmniboxBuffer, OmniboxClassifier, OmniboxDestination, OmniboxState, PastedText, SearchTemplate,
    TextEdit,
};
pub use domain::render_tree::{UiHitTarget, UiNode, UiNodeChildren, UiNodeKind, UiRenderTree};
pub use domain::scrollbar::{
    ARROW_STEP, AxisBar, BarAction, BarHighlight, BarSpot, ScrollbarPart, ScrollbarPress,
    ScrollbarTheme, Scrollbars, Span,
};
pub use domain::theme::{self, ChromeHeight, OmniboxTheme, Theme};
