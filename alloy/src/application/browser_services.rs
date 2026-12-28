//! The collaborators one browser session runs on.

use std::sync::Arc;
use std::time::Duration;

use browser::{FetchRequest, FetchResult, NavigationId};

use crate::application::clock::Clock;
use crate::application::fetch_channel::FetchInbox;
use crate::application::ports::{FetchExecutor, IdlePause};

/// Font, fetching, pacing and time collaborators of one browser session.
///
/// Bundled so the event loop stays statically dispatched (`F`, `X` and `W` are
/// monomorphised — no `dyn`) without every function repeating the arguments.
///
/// The executor and the inbox are a pair: results the executor finishes are
/// the ones the session drains. Subresource discovery is not a service of the
/// session: the browsing context owns it (`core/browser`).
pub struct BrowserServices<F, X, W> {
    font_provider: Arc<F>,
    fetch_executor: X,
    fetch_inbox: FetchInbox,
    idle_pause: W,
    /// Boxed: tests swap it on a built session, and it is read on input only.
    clock: Box<dyn Clock>,
}

impl<F, X, W> BrowserServices<F, X, W> {
    /// Services over `font_provider`, the `fetch_executor` whose results
    /// arrive in `fetch_inbox`, the `idle_pause` an idle loop waits with and
    /// the `clock` the session's time is read from.
    #[must_use]
    pub const fn new(
        font_provider: Arc<F>,
        fetch_executor: X,
        fetch_inbox: FetchInbox,
        idle_pause: W,
        clock: Box<dyn Clock>,
    ) -> Self {
        Self {
            font_provider,
            fetch_executor,
            fetch_inbox,
            idle_pause,
            clock,
        }
    }

    /// Takes the time from `clock` from now on.
    pub fn set_clock(&mut self, clock: Box<dyn Clock>) {
        self.clock = clock;
    }

    /// Time since the session began.
    #[must_use]
    pub fn now(&self) -> Duration {
        self.clock.elapsed()
    }

    /// The font used for layout measurement and painting.
    #[must_use]
    pub const fn font_provider(&self) -> &Arc<F> {
        &self.font_provider
    }

    /// The executor fetches go through.
    #[must_use]
    pub const fn fetch_executor(&self) -> &X {
        &self.fetch_executor
    }
}

impl<F, X: FetchExecutor, W: IdlePause> BrowserServices<F, X, W> {
    /// Starts `request` on the executor on behalf of `navigation`.
    pub fn execute(&self, request: FetchRequest, navigation: NavigationId) {
        self.fetch_executor.execute(request, navigation);
    }

    /// The next finished fetch already waiting, if any.
    #[must_use]
    pub fn next_ready_fetch(&self) -> Option<FetchResult> {
        self.fetch_inbox.next_ready()
    }

    /// Waits briefly after a pump cycle that found nothing to do.
    pub fn pause_idle(&self) {
        self.idle_pause.pause();
    }
}
