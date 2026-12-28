# Changelog

All notable changes to this project are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project follows
[Semantic Versioning](https://semver.org/).

A pull request that changes `alloy/`, `core/`, `devtools/` or `extension/` adds one bullet under `Unreleased`, ending
`(#issue, #PR)`, or carries the `skip-changelog` label. `tools release bump` moves `Unreleased` under the new version,
and that section becomes the release notes.

## [Unreleased]

### Added

- The `font` shorthand, so pages that set type with it no longer lose weight, size, line height and family, and size
  keywords such as `large` in `font-size` (#67, #540).
- Back, forward and reload buttons left of the address bar. While a page loads, reload becomes stop, and Escape on the
  page stops it too (#499, #529).
- Draggable scrollbars beside pages wider or taller than the window, with arrow buttons and click-to-jump on the track
  (#468, #528).
- Underlines, overlines and line-throughs in all five styles, so links are now underlined (#57, #520).
- List bullets and numbers, the `<details>` triangle, and the `list-style` properties (#71, #519).

### Changed

- Text wraps at Unicode line-break points, and `text-transform`, `pre-wrap`, `pre-line`, `overflow-wrap`, `word-break`,
  `<wbr>` and soft hyphens now take effect (#56, #243, #526).
- The address bar selects with mouse or keyboard, moves and deletes by word, undoes and redoes, and scrolls long
  addresses to keep the caret in view (#516, #527).
- The third-party notices of the Linux archives state that KDE's blur protocol, compiled into the binary, is under the
  LGPL, and where its public source is (#523, #541).

### Fixed

- A word split at a soft hyphen right before a tag shows the hyphen, a line that starts with a styled element wraps
  correctly, and pages with very many soft hyphens no longer stall (#531, #538).
- Jumping to a section while another page loads cancels that page's download if it has not started, and the address
  bar's undo history keeps to its memory limit past 100 steps (#551, #552).
- Cutting from the address bar keeps the text if the clipboard refuses it (not on Wayland yet); pages with many style
  sheets or characters no font has load faster; invisible characters no longer take up space; a redirected return
  through back or forward no longer jumps to the old page's scroll position (#521, #522).
- Text typed while the address bar is still being clicked is kept, Escape ends a drag there, Stop also cancels downloads
  not yet started, and the bar's undo history no longer grows without bound (#532, #539).

## [0.6.0] - 2026-12-26

The first tagged release. It summarizes everything delivered from v0.1 to v0.6; the commit history has the detail. The
tagged commit also holds the v0.7.0 work merged before the release process landed.

### Added

- v0.1: the `RuntimeEngine` port, the Rhai backend and `alloy --script`.
- v0.2: a scriptable, sandboxed DOM.
- v0.3: the `DisplayList`, the CPU rasterizer, PNG output and real text.
- v0.5: opening `http` and `https` pages in a native window and `alloy render`, over hand-written HTML, CSS layout and
  HTTP layers.
- v0.6: the Nix flake as the development environment, the mold linker and CI caching.
- v0.7.0, in part: scrolling, back and forward with the last few pages kept in memory, and reload.
- v0.7.0, in part: pasting, copying, cutting and selecting all in the address bar.
- v0.7.0, in part: text at its computed size in installed fonts, with line height, letter and word spacing and justify.
- v0.7.0, in part: more CSS (`:root`, `flex` and `order`, min and max sizes, flex gap, overflow clipping and opacity)
  and fixes from code review.
- Release archives with the licence notices of the third-party code in the binary (#324, #502).

[Unreleased]: https://github.com/jaoppb/alloy/compare/v0.6.0...HEAD
[0.6.0]: https://github.com/jaoppb/alloy/releases/tag/v0.6.0
