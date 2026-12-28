# ADR-0037: The System Font Keywords Ask the Host, Once

- **Status**: Accepted
- **Deciders**: Architecture Team
- **Date**: 2026-12-28

---

## Context and Problem Statement

`font: caption`, `icon`, `menu`, `message-box`, `small-caption` and `status-bar` name the fonts of the operating
system's own interface (CSS Fonts 4 §2.7). The cascade asks a `css::SystemFonts` port for them (#67). Answering means
asking a Linux settings portal over D-Bus, Win32 or AppKit, while the cascade runs on the event loop.

## Considered Options

- **Linux: `zbus`.** The maintained library; 67 crates, an async runtime inside, about 70 s of build.
- **Linux: `rustbus`.** Blocking and small (17 crates), with old `nix` and `syn` versions.
- **Linux: `dbus`.** Binds the C library `libdbus`.
- **Linux: a client of our own** for the one call, in safe `std`.
- **When to ask:** at first use with a bounded wait; at startup with no wait; or at first use with a relayout when the
  answer arrives.

## Decision Outcome

`core/platform` answers a `UiFontQuery` port (`ADR-0022`), and `alloy`'s `HostSystemFonts` adapts it to
`css::SystemFonts`. `BrowserApp::with_system_fonts` gives it to the window; `alloy render`, goldens and tests keep
`DefaultSystemFonts` and never ask the host (`ADR-0016`).

- **Linux**: our own D-Bus client calls `org.freedesktop.portal.Settings.ReadOne` (`Read` on portals before 1.17) for
  GNOME's `font-name` and `text-scaling-factor`, then KDE's `kdeglobals` font. All six keywords take that font. Only
  `unix:` bus addresses are used, messages are bounded at 64 KiB, and one deadline covers the exchange.
- **Windows**: `SystemParametersInfoForDpi` at 96 DPI, one font per keyword (`icon` is the icon title font), under the
  "Text size" setting. The calls are `unsafe` and live in `core/windows-fonts` (`ADR-0018` amendment).
- **macOS**: `NSFont`'s font for each role, through the safe methods of `objc2-app-kit`.
- **Sizes**: a Linux point is 96/72 CSS pixels; a macOS point is one.
- **Family**: the reported name, then `sans-serif`.
- **When**: at the first keyword, on a thread of its own. The loop waits at most 100 ms, once per run; what has arrived
  by then is the answer until exit (`ADR-0019` amendment).

### Consequences

- **Positive**: no new crate on Linux, and a page without a keyword costs nothing.
- **Negative**: a parser of our own for bytes from a local daemon. A page using a keyword may be up to 100 ms late,
  once. Pages using one look different from one machine to another. A change of the system font is seen at the next
  start.
- **Negative**: macOS names a hidden family (`.AppleSystemUIFont`), which the font index does not match, so such text is
  drawn in `sans-serif` at the system size. Windows and macOS are only checked by CI. A KDE desktop's font string is
  tested against recorded values only.
