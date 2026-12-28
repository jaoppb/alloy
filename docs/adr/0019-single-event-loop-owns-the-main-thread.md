# ADR-0019: A Single Event Loop Owns the Main Thread

- **Status**: Accepted (drafted in v0.5 Phase 0; finalised in Phase C2 / P)
- **Deciders**: Architecture Team
- **Date**: 2026-09-03 (accepted 2026-09-05)

---

## Context and Problem Statement

The roadmap marks "two loops fighting over the main thread" as a hazard of integration point **I5** (`ROADMAP:318`), and
I5 is v0.9. But v0.5 is the **first version to have a loop at all**: `winit` takes ownership of the main thread, and
that ownership is irreversible once network I/O, hot-reload watching (F11) and a JS event loop (F10) arrive. Deciding
the model in v0.5 costs design; deciding it in v0.9 costs a rewrite.

`core/network` also needs blocking I/O — DNS (`std::net::ToSocketAddrs`), TCP connect, the TLS handshake, body reads —
and `RuntimeEngine` is a **synchronous** trait (`PRD-002`). Introducing an async executor just to cross it at every hook
buys a problem nobody asked for.

---

## Decision Drivers

- `winit`'s `EventLoop::run` consumes the calling thread and must be the main thread on macOS and Windows.
- No async runtime: the `RuntimeEngine` signature is not `async`, and the `<10μs` hook budget (`PRD-001:96`) has no room
  for executor overhead per traversal.
- F11 (hot-reload watcher) and F10 (JS event loop) must slot into whatever model v0.5 picks without a redesign.

---

## Considered Options

- **Option 1 — `tokio` (or any async executor) drives everything**, `winit` on a spawned thread. Fights `winit`'s
  main-thread requirement on macOS/Windows; drags an executor across every synchronous hook.
- **Option 2 — the window event loop owns the main thread; blocking I/O runs on a `std` thread pool and returns results
  as loop events over a channel.** No async runtime. Each future producer (hot-reload watcher, JS loop) is one more
  sender / consumer on the same loop.

---

## Decision Outcome

Chosen option: **Option 2.**

- **The window event loop is the sole owner of the main thread.** `WindowSystem::pump_events` is pull-driven from that
  thread.
- **All blocking I/O runs on a worker of a `std::thread` pool.** `HttpTransport::execute`, DNS resolution, and file
  reads never run on the main thread. Results return over `std::sync::mpsc` as an event the same loop drains. The pool
  is fixed (#204): six workers take any fetch, a seventh takes only stylesheets and an eighth only documents, so a page
  cannot start more threads whatever it references. Waiting stylesheets are taken before images. A new document discards
  the superseded jobs still queued, and so do a stop and a page shown from the cache, which tell the executor with
  `BrowserEffect::FetchesSuperseded` (#532); running ones are not cancelled, so a new page's images can wait behind the
  old ones. This replaces the thread-per-fetch wording of the #111 and #114 amendments below.
- **No async runtime, no `tokio`.** The `RuntimeEngine` trait stays synchronous.
- `Presenter` is `Send` (it may live on a render worker); `WindowSystem` is deliberately **not** `Send + Sync` (it owns
  the main thread).

This is written as a contract item in `docs/architecture/window-system-port-contract.md` (ADR-0011 item 5), not left as
a convention F10/F11 could unknowingly break.

### Consequences

- **Positive**: I5 is largely pre-solved. The F11 watcher is one more producer on the channel; the F10 JS loop is one
  more consumer on the same loop. No executor to thread through hooks.
- **Negative**: a hand-rolled thread pool + channel plumbing in `alloy/src/application/event_loop/` instead of a
  batteries-included runtime. Long CPU-bound work on the main thread (large relayout) still blocks the loop — mitigated
  by per-frame coalescing, not by preemption.

---

## Addendum — 2026-09-05: repaint is a distinct signal from relayout (v0.5 Phase I4)

The first `alloy <url>` sessions on Wayland opened a window that stayed blank. Two gaps in the pull-driven loop:

1. **The loop presented a frame only when content changed** (`session.dirty`: a navigation, resize, image, or
   stylesheet). It never asked the platform to repaint and it dropped `WindowEvent::RedrawRequested`. On Wayland the
   first `present` frequently lands on a surface the compositor has not configured yet and is discarded — with no redraw
   path, no further frame is ever produced.
2. **The main-document fetch rendered a silently-empty document.** A non-`2xx`, an empty body, or a non-UTF-8 body all
   became `html::parse("")` → a blank white window, logged only as success. (Fixed in
   `alloy/src/infrastructure/http_fetch/document.rs`: those are now typed `AlloyError`s that fall back to the visible
   error card.)

**Decision.** _Relayout_ (rebuild the display list, bump `LoopStats::relayouts`) and _repaint_ (re-blit the cached
frame, no pipeline) are separate operations. `WindowSystem` gains **`request_redraw(&mut self)`** — a
Command–Query-Separation command, no return, no failure channel, a silent no-op before a window exists — asking the
backend to deliver a `RedrawRequested` on a following `pump_events`. The loop:

- caches the pixels of each presented frame in the `Compositor`;
- calls `request_redraw()` after every relayout, so a compositor that dropped the present re-delivers a redraw once the
  surface is live;
- serves `RedrawRequested` (compositor expose/occlusion included) with a **repaint** — no relayout, `relayouts`
  untouched, so the I4 per-pump coalescing proof is unaffected.

`request_redraw` is the only idiomatic winit signal robust against compositors that repaint only when asked. `alloy`
owns every `WindowSystem` impl (`WinitSystem` → `Window::request_redraw`; `HeadlessWindowSystem` → enqueue a
`RedrawRequested`), so the port method is small. `window::PORT_SCHEMA_VERSION` moves `1 → 2`; the
`window-system-port-contract.md` migration table records it. The port had not yet frozen (`I4` is not merged to `main`),
so this is a pre-freeze change, not a contract break.

---

## Amendment — 2026-10-23: navigation supersession by `NavigationId` (#111, `ADR-0026`)

The loop used to supersede a navigation by **replacing the channel** its workers report on (`e832b6a`): dropping the old
receiver discarded what its workers had already queued and made their later `send` fail. That kept stale results out,
but only a real thread, a real channel and a sleep could prove it.

**Decision.** The document state moves into the pure `core/browser` crate, which never spawns or owns a channel. Every
navigation mints a `NavigationId { context, sequence }`; every `BrowserEffect::Fetch` is stamped with it, the worker
sends back a `FetchResult` carrying the same stamp, and `BrowsingContext::complete` drops (and logs) any result whose id
is not the latest. This covers subresources too: a stylesheet or image result from the page the user left is dropped, so
an `ImageId` — a DOM node index every document reuses — cannot name an `<img>` of the new page.

The trade: stamping is a comparison the channel swap did not need, and one channel now lives for the whole session. What
it buys is a browser crate whose supersession rules are plain unit tests (`core/browser` `browsing_context/tests.rs`)
with no threads and no sleeps. The executor is `alloy/src/infrastructure/thread_fetch.rs` (below): one `std::thread` per
`FetchRequest`, unchanged in spirit (thread per fetch, no pool, no cancellation).

Link clicks use the same discipline: a `RegionId` carries a `LayoutEpoch` that bumps on every layout and document swap,
and a stale one is logged and ignored instead of resolving to whatever now sits at its index.

## Amendment — 2026-10-24: fetch workers behind a port (#114)

The decision above — blocking I/O on `std::thread` workers, results over `std::sync::mpsc` as an event the same loop
drains — stands. What moves is _who names the thread_: `alloy`'s application layer calls the `FetchExecutor` port
(`execute(FetchRequest, NavigationId)`, returning at once) and `alloy/src/infrastructure/thread_fetch.rs` implements it
with a thread per fetch. The executor is built over a `FetchOutbox`; the loop's session owns the matching `FetchInbox`
and drains it, so every `FetchResult` still arrives stamped with its `NavigationId` and therefore its `ContextId`.
`ImageDecoder` (`PngImageDecoder`) and `IdlePause` (`SleepPause`, the 4 ms idle poll) are ports for the same reason: the
only code in `alloy` that spawns a thread, sleeps, calls `HttpTransport::execute` or decodes image bytes is under
`alloy/src/infrastructure/`, and `arch-lint.toml` (`alloy-application-no-threads-or-decoding`) keeps `std::thread` and
`graphics::decode_png` out of `alloy/src/application/**`. A test injects a synchronous executor that fetches on the
caller's thread, so the pump tests need no sleep.

A worker thread nobody joins would die silently, so the adapter names its threads (`alloy-fetch`) and traps a panic in
the fetch (`catch_unwind`, a second deliberate exception beside trapped script panics) or a refused thread spawn, and
answers with `FetchRequest::failed`: a failure payload shaped like the request's success, stamped with its
`NavigationId`, so the page shows an error instead of loading forever. Every request, document or subresource, goes
through the `RequestPolicy` before the transport (PRD-009 §3.3).

---

## Amendment — 2026-10-27: three damage signals and a layered compositor (#108, epic #110)

The addendum above has two signals: relayout (everything) and repaint (re-present the cached frame). A change to the
chrome alone — omnibox text, focus, selection — fits neither: it needs new chrome pixels but not a new layout. With only
two signals it had no correct path, so typing was invisible until the next relayout (#116), and a viewport shorter than
the chrome made the relayout fail and end the session (#118).

**Decision.** `alloy`'s `Compositor` (`alloy/src/application/compositor/`) owns the raster backends, reaches them only
through the `RenderBackend` port (injected at the composition root), and caches the **chrome** and **content** layers as
separate pixel buffers. A change is reported as `Damage`, accumulated per pump cycle:

| Signal                 | Re-rasters                       | Bumps `stats.relayouts` |
| ---------------------- | -------------------------------- | ----------------------- |
| `Damage::Chrome`       | the chrome strip, then recompose | **never**               |
| `Damage::Content`      | cascade → layout → paint → content raster, then recompose | yes — the only path |
| `Damage::Viewport`     | both layers, at sizes recomputed from the viewport | only if content rows were laid out |
| `RedrawRequested`      | nothing — re-presents the composed frame | no       |

- **`Damage::Chrome` never increments `stats.relayouts`.** Typing in the omnibox must not relayout the DOM (epic #43),
  and the presented chrome rows must show the typed text.
- **Coalescing is unchanged in kind:** damage is one flag per layer, so N signals in a pump cycle cost at most one
  chrome raster and one content relayout, and one present.
- **An empty content layer is valid.** A viewport no taller than the chrome composes the top of the chrome and no
  content; the document is not laid out and `relayouts` does not move. Growing the viewport lays it out again.
- **Nothing is presented until both layers exist:** a chrome change before the first document is rastered but not shown,
  as a resize before the first document always was.
- `RenderBackend` gains `bind_images` (`graphics::PORT_SCHEMA_VERSION` 3 → 4, `PRD-005` §6): the compositor keeps one
  long-lived backend per layer, so the content backend's image source must follow the current document instead of being
  fixed at construction. Fonts stay constructor-bound.

The trade: two backends and two cached buffers instead of one, and a compose (a memory copy of the viewport) on every
chrome change. What it buys is that the chrome and the page invalidate independently, and that the compositor is the one
place that knows how a viewport divides into layers.

## Amendment — 2026-10-28: the loop pumps, folds and dispatches; one executor carries effects out (#115, epic #110)

`Session` held sixteen fields and ran every effect itself. It is gone. The pieces are:

- **`event_loop/`** is only the loop: `pump_once` drains the window and the fetch inbox, `PumpEvents` folds one drain
  (last resize wins, any number of redraws are one repaint, a click lands where the pointer was; clicks, keys, commits
  and the last resize keep arrival order, #318), and the result is handed to `BrowserApp`. An `arch-lint` rule
  (`event-loop-pump-fold-dispatch-only`) keeps `css`, `dom`, `std::thread` and the software backend out of it.
- **`BrowserApp`** (`application/browser_app/`) owns the browsing context, the chrome, the pending damage and the
  compositor, and is the entry point (`run`, `run_until`, `run_until_first_frame`; the free `run_browser*` functions
  were deleted, no alias).
- **`EffectExecutor`** (`application/effects/`) is the only place the chrome and the browsing context meet: it borrows
  both for one dispatch and carries out `UiEffect` and `BrowserEffect` (`Navigate`, `SubmitRejected`, `FollowLink`,
  `ChromeDamaged`, `Fetch`, `NavigationStarted`/`DocumentLoaded`, `ContentDamaged`, `TitleChanged`). It owns nothing and
  is not generic over the window: a window command it cannot issue itself waits in a pending slot `BrowserApp` owns,
  which `pump_once` (the only holder of the `WindowSystem`) drains after fetches complete — `TitleChanged` →
  `PendingTitle` → `set_title` (#84). Hover → `cursor_for` → `set_cursor` (#68) is not wired: the browser emits no such
  effect yet.
- **Keymap seam (#110 decision 25):** `KeymapSource` is a port; the composition root resolves it once with
  `resolve_keymap` (default `DefaultKeymapSource`, which supplies nothing and so resolves to `Keymap::default()`), and
  `BrowserApp::reload_keymap` re-resolves it. No script call sits on the key-press path; #50 plugs a script in here.
- `LoopStats` is a value object with private fields; only the loop records a relayout.
- `initial_window_attributes` moved to `alloy/src/composition.rs`.

`ImageDecoder`, `IdlePause` and the `FetchInbox` channel stay separate ports (#114's decision stands).

2026-11-08, epic #110 Definition-of-Done pass: the `impl BrowserApp` block that applies one cycle's folded window input
(`apply_input`, over the `WindowInput` value `PumpEvents` yields) moved from `event_loop/dispatch.rs` to
`browser_app/dispatch.rs`, where the type it extends lives; the fetch-inbox drain stayed in `pump_once`. `event_loop/`
is only the loop and its fold (`run_loop`/`pump_once`, `Cycle`, `PumpEvents`, `WindowInput`), as #115's acceptance
asked.

## Amendment — 2026-12-25: one failed frame never ends the session (#236)

A raster or present error used to leave `pump_once` and close the browser.

**Decision.** Only the window system ends the loop with an error: `pump_once` returns `Err` for a failing
`WindowSystem::pump_events` and for nothing else.

- **A failed content raster** is logged and shows the error card in the content layer, or nothing when the card fails
  too. The next content damage tries the real page again.
- **A failed chrome raster** keeps the last strip, or a blank one, and is tried again with the next damage of any kind,
  never by a `RedrawRequested` alone.
- **A refused present** is logged and keeps the composed frame. The loop asks for a redraw up to 3 times in a row, then
  waits for the next redraw or damage. A successful present starts the count over.

This changes two statements of the 2026-10-27 amendment. A layout takes effect only once a frame showing it is
presented: until then its link regions are not clickable and it is not counted. So after a refused present, the present
that finally shows the page bumps `stats.relayouts`, even when a `RedrawRequested` or `Damage::Chrome` asked for it.
Each layout still counts at most once, and neither signal lays anything out.

## Amendment — 2026-12-26: scrolling is a fourth damage signal (#371)

**Decision.** `Damage::Scroll` joins chrome, content and viewport damage: the page moved and nothing else changed. It
never runs cascade, layout or paint and never changes `LoopStats::relayouts`; several scrolls in one cycle cost one
shift. With content or viewport damage in the same cycle, only the full draw at the new offset happens.

- **Shift and fill.** The content layer stays viewport-sized. The compositor keeps the `DisplayList` of the last layout,
  moves the layer's pixels by whole pixels and rasters only the exposed strips (at most one per axis), each from a
  translated copy of the list (`DisplayList::translated`) on a strip-sized surface. A move of a viewport or more redraws
  the whole layer. The `RenderBackend` port does not change.
- **Failure.** A strip that cannot be rastered redraws the layer whole. If that fails too the last good pixels stay and
  the document's offset goes back to the one they show. The error card does not scroll.
- **Hit testing.** Link regions stay in document coordinates; `UiRenderTree` applies the offset at the content node,
  updated only when a frame at that offset is presented, so a click in the same batch as a scroll hits what was on
  screen.

The wheel movement crosses the loop whole, as a `KeyEvent` does: what its modifiers mean is `core/ui`'s to decide.

## Amendment — 2026-12-26: only back-to-back resizes coalesce (#480)

**Decision.** A resize replaces the previous one only when it is the last entry of the batch. In "resize, click, resize"
both resizes stay, so the click is hit-tested against the viewport it happened in. This replaces the "last resize wins"
rule of #318 and of the 2026-10-28 amendment. A batch still costs at most one raster of each layer and one present.

The digest that finds two images with the same pixels is computed on the fetch worker, next to the decoding
(`browser::DecodedPicture`), so the loop only compares pictures whose digests match.

## Amendment — 2026-12-25: history changes when a page lands (#372)

The browsing context keeps the session history. A navigation that fetches is only _pending_ until its document or error
page is installed under the current `NavigationId`; a superseded one leaves no entry. Back and forward fetch the entry
again through the same supersession, except between section entries of the document on screen, which move without a
fetch. A press of a mouse button other than the left one crosses the loop whole, like a key.

Reload (#373) is a traversal to the entry shown: it supersedes a load in flight, adds no entry and restores the offset.
With no entry it does nothing, so it never cancels the first load.

## Amendment — 2026-12-26: the clipboard is read off the loop (#498)

A clipboard read waits for another program. `alloy`'s `ThreadClipboard` reads and writes on two threads of its own; a
paste is asked for on one pump and its answer is folded in on a later one. A late answer is dropped if the user has
touched the address bar, or a navigation started, since the key.

## Amendment — 2026-12-28: one bounded wait, for the system fonts (#67, `ADR-0037`)

The cascade runs on the loop and needs the answer where it stands. The first system font keyword of a run starts a
thread that asks the host, and the loop blocks on its channel for at most 100 ms. This is the one place the loop waits
for something outside the process. The wait happens once; a later answer is dropped, and the thread is never joined, so
it cannot hold up exit. A Linux portal answered in 15 to 25 ms on the machine this was written on.
