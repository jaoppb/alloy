# ADR-0033: A Clipboard Port over `smithay-clipboard` and `arboard`

- **Status**: Accepted
- **Deciders**: Architecture Team
- **Date**: 2026-12-26

---

## Context and Problem Statement

The address bar needs paste, copy and cut (#498). `winit` gives no access to the clipboard. On Wayland only the program
with the keyboard focus may use it, over the connection that has the focus, or over the privileged data-control protocol
that GNOME does not offer. Reading waits for whichever program owns the clipboard.

## Considered Options

- **`arboard` alone.** No `unsafe` of ours. On Wayland it uses data-control, and without it (GNOME) goes through
  XWayland.
- **`smithay-clipboard` with `arboard` elsewhere.** Native on every Wayland compositor. Adopting `winit`'s display is
  one `unsafe` call in our code.
- **`copypasta`.** Wraps `smithay-clipboard` behind the same `unsafe` call, and adds nothing we need.
- **Our own backends.** No library, and bounded reads, but `unsafe` on Wayland, Windows and likely macOS, and much more
  than #498 asks. Left to #514.

## Decision Outcome

A new leaf crate `core/clipboard` holds the port (`PRD-012`), separate from `core/window`: it needs a display handle and
nothing else of the window system. Behind it, `smithay-clipboard` on Wayland and `arboard` (no default features)
elsewhere.

- `smithay-clipboard` is pinned at 0.7.2, which uses `winit`'s `smithay-client-toolkit`.
- The `unsafe` call lives alone in `core/wayland-clipboard`, behind a safe function that takes anything with a display
  handle. The wrapper owns that handle and drops the clipboard before it. `ADR-0018` is amended.
- `alloy` calls the port from two threads of its own (`ADR-0019`), one to read and one to write.
- A cut removes the address only when the write has been answered, and only if the user has not touched the bar since
  (#521).
- That guarantee does not hold on Wayland. `smithay-clipboard` 0.7.2 only queues the store and drops it when no seat was
  seen or the window has no keyboard focus, and nothing says so: the write answers `Ok` and the cut removes the text. It
  takes the focus leaving between the key press and the write. Closing it belongs to the backends of our own (#514).
- `core/window`'s `winit` adapter hands out its display handle (schema 9).

### Consequences

- **Positive**: copy and paste work on GNOME Wayland without XWayland, and nothing above the port names a library.
- **Negative**: two libraries to follow. `deny.toml` allows `BSL-1.0` (`clipboard-win`, Windows) and a second
  `objc2-app-kit`. Reads are not bounded, so the address bar's limit applies after the text is in memory. On Linux the
  copied text is lost at exit without a clipboard manager. Windows and macOS are only checked by CI.
