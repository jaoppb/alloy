//! The v0.5 Phase I4 event loop (`ADR-0019`): pump, fold, dispatch, present.
//!
//! A single [`WindowSystem`] owns the main thread. Every blocking fetch is
//! handed to the [`FetchExecutor`] port (`infrastructure` runs it on a fixed
//! pool of worker threads); its result comes back over `std::sync::mpsc` as one more
//! event this loop drains. **No async runtime.** The loop only folds what it
//! observed and hands it to [`BrowserApp`], whose `EffectExecutor` is the one
//! place effects are carried out.
//!
//! Coalescing is the same mechanism for both resize and subresource arrival:
//! one pump cycle drains *every* window event and *every* queued background
//! result before deciding whether to relay out, and relays out **at most
//! once** per cycle. Ten resizes or fifty image arrivals queued between two
//! pump cycles cost one relayout, not ten or fifty.
//!
//! [`FetchExecutor`]: crate::application::ports::FetchExecutor

mod pump_events;
#[cfg(test)]
mod pump_events_tests;
mod window_input;

pub(crate) use self::window_input::{OrderedInput, WindowInput};

use graphics::{FontProvider, RenderBackend};
use tracing::trace_span;
use window::{Presenter, PumpStatus, WindowSystem};

use self::pump_events::PumpEvents;
use crate::application::browser_app::BrowserApp;
use crate::application::compositor::Presented;
use crate::application::loop_stats::LoopStats;
use crate::application::phase::PHASE;
use crate::application::ports::{FetchExecutor, IdlePause};
use crate::error::AlloyError;

/// Pumps `app` until the window closes or `should_stop` answers `true`.
pub(crate) fn run_loop<S, R, F, X, W, B>(
    system: &mut S,
    presenter: &mut R,
    app: &mut BrowserApp<F, X, W, B>,
    mut should_stop: impl FnMut(&LoopStats) -> bool,
) -> Result<LoopStats, AlloyError>
where
    S: WindowSystem,
    R: Presenter,
    F: FontProvider + 'static,
    X: FetchExecutor,
    W: IdlePause,
    B: RenderBackend,
{
    loop {
        let cycle = pump_once(system, presenter, app)?;
        if cycle.status == PumpStatus::Exit || should_stop(&app.stats()) {
            return Ok(app.stats());
        }
        if !cycle.did_work {
            app.pause_idle();
        }
    }
}

/// What one pump cycle ended with: whether to keep going, and whether it
/// observed *anything* (a window event, a background message). The caller idle-sleeps
/// on a cycle that did no work, purely to avoid busy-spinning a CPU core; it plays no
/// part in the coalescing invariant.
pub(crate) struct Cycle {
    pub(crate) status: PumpStatus,
    pub(crate) did_work: bool,
}

/// One iteration: drain every window event, drain every background-fetch
/// result waiting right now, hand the window any title a new document asked
/// for (#84), and — only if something actually changed —
/// relay out and present exactly once ("drain everything currently available,
/// then relay out at most once").
pub(crate) fn pump_once<S, R, F, X, W, B>(
    system: &mut S,
    presenter: &mut R,
    app: &mut BrowserApp<F, X, W, B>,
) -> Result<Cycle, AlloyError>
where
    S: WindowSystem,
    R: Presenter,
    F: FontProvider + 'static,
    X: FetchExecutor,
    W: IdlePause,
    B: RenderBackend,
{
    let mut events = PumpEvents::starting_at(app.pointer_position(), app.pointer_is_held());
    let window_status = trace_span!(target: PHASE, "pump")
        .in_scope(|| system.pump_events(&mut |event| events.observe(&event)))?;
    app.track_pointer(events.pointer_position());

    trace_span!(target: PHASE, "input").in_scope(|| app.apply_input(events.take_input()));
    app.tick_pointer();
    trace_span!(target: PHASE, "fetch").in_scope(|| complete_ready_fetches(app, &mut events));
    while let Some(reply) = app.next_ready_clipboard_reply() {
        events.observe_reply();
        app.complete_clipboard_reply(reply);
    }
    if let Some(title) = app.take_title() {
        system.set_title(title);
    }
    app.refresh_bar_highlight();
    if let Some(icon) = app.take_cursor() {
        system.set_cursor(icon);
    }

    let shown = app.render(presenter);
    let outcome = match shown {
        Presented::Unchanged | Presented::NotYet if events.needs_repaint() => {
            app.repaint(presenter)
        }
        other => other,
    };
    // A failed present asks for a redraw too, which retries it (#236).
    if shown.is_shown() || outcome.wants_retry() {
        // Re-arm the platform redraw: on Wayland the present just made can be
        // dropped by a not-yet-configured surface, and the RedrawRequested
        // this schedules re-blits the composed frame once it is live.
        system.request_redraw();
    }

    Ok(Cycle {
        status: events.status(window_status),
        did_work: events.did_work(),
    })
}

/// Hands `app` every fetch result waiting right now.
fn complete_ready_fetches<F, X, W, B>(app: &mut BrowserApp<F, X, W, B>, events: &mut PumpEvents)
where
    F: FontProvider + 'static,
    X: FetchExecutor,
    W: IdlePause,
    B: RenderBackend,
{
    while let Some(result) = app.next_ready_fetch() {
        events.observe_reply();
        app.complete_fetch(result);
    }
}
