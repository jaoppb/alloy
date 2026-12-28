//! Ports the application layer calls and `infrastructure` implements
//! (`ADR-0010`): the application says *what* to fetch or decode, never which
//! thread or codec does it.

use browser::{FetchRequest, NavigationId, SessionHistory};
use graphics::Framebuffer;
use ui::KeymapBinding;

use crate::error::AlloyError;

/// Runs the fetches `core/browser` asks for (`BrowserEffect::Fetch`).
///
/// `execute` never blocks the caller: it takes the work on and returns. The
/// outcome comes back as a `FetchResult` stamped with `navigation` — and so
/// with its `ContextId` (#110 decision 14) — on the [`FetchInbox`] the
/// executor was built over, where the loop drains it (`ADR-0019`). Every request
/// of the latest navigation is answered. There is no cancellation: a superseded
/// navigation's running fetch still reports and the browsing context drops it by
/// id, while one not yet started may be discarded and never report (#204).
///
/// [`FetchInbox`]: crate::application::fetch_channel::FetchInbox
pub trait FetchExecutor {
    /// Starts fetching `request` on behalf of `navigation`.
    fn execute(&self, request: FetchRequest, navigation: NavigationId);

    /// Drops the fetches not yet started of the other navigations of
    /// `current`'s context (`BrowserEffect::FetchesSuperseded`). Running ones
    /// finish.
    fn discard_superseded(&self, current: NavigationId);
}

/// What the loop does when a pump cycle found nothing to do.
///
/// It keeps the loop from spinning a CPU core while a fetch is in flight
/// (`ADR-0019`: no async runtime and no OS wait primitive spanning the window
/// and the fetch channel).
pub trait IdlePause {
    /// Gives the CPU up for a short while.
    fn pause(&self);
}

/// Turns the bytes of a fetched image into pixels.
///
/// Declared here with its sibling ports (#114), though nothing in `application`
/// calls it: `infrastructure` composes it inside `HttpFetcher::fetch_image`. It
/// is `Send + Sync + 'static` because that fetcher crosses threads in an `Arc`,
/// which the two sibling ports, driven from the loop's own thread, never do.
pub trait ImageDecoder: Send + Sync + 'static {
    /// Decodes `bytes`, or says why they are not a supported image.
    fn decode(&self, bytes: &[u8]) -> Result<Framebuffer, AlloyError>;
}

/// Where the key bindings come from (#110 decision 25).
///
/// The composition root asks once before the loop and again on reload; the loop
/// itself never calls it, so a script that supplies bindings costs nothing on
/// the key-press path (PRD-001's 10 µs budget). Bindings are unvalidated text:
/// [`resolve_keymap`] keeps the valid ones and the Rust default when none is.
///
/// [`resolve_keymap`]: crate::application::keymap::resolve_keymap
pub trait KeymapSource {
    /// The bindings this source supplies right now; empty means "the default".
    fn bindings(&self) -> Vec<KeymapBinding>;
}

/// Keeps the session history across restarts (#501).
///
/// The loop calls it, so neither method waits for a disk except as `close`
/// says.
pub trait HistoryKeeper {
    /// Saves `history`, without waiting for it to be written.
    fn keep(&self, history: SessionHistory);

    /// Saves `history` as what the session ended with, and returns once it is
    /// written.
    fn close(self: Box<Self>, history: SessionHistory);
}
