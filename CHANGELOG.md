# Changelog

All notable changes to this project are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project follows
[Semantic Versioning](https://semver.org/).

A pull request that changes `alloy/`, `core/`, `devtools/` or `extension/` adds one bullet under `Unreleased`, ending
`(#issue, #PR)`, or carries the `skip-changelog` label. `tools release bump` moves `Unreleased` under the new version,
and that section becomes the release notes.

## [Unreleased]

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
- Release archives with the licence notices of the third-party code in the binary (#324, #502).

[Unreleased]: https://github.com/jaoppb/alloy/compare/v0.6.0...HEAD
[0.6.0]: https://github.com/jaoppb/alloy/releases/tag/v0.6.0
