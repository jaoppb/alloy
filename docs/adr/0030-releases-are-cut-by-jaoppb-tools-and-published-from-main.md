# ADR-0030: Releases Are Cut by `jaoppb/tools` and Published From `main`

- **Status**: Accepted
- **Deciders**: Maintainer
- **Date**: 2026-12-25

---

## Context and Problem Statement

The workspace said `0.1.0` while v0.6.0 was delivered, no release tag or changelog existed, and `SECURITY.md` asked
reporters for a version they could not name (#324).

## Decision

1. **`main` carries the last released version.** It changes only in a release's bump pull request.
2. **`jaoppb/tools` cuts releases** (`[release]` in `tools.toml`): `release issue` files the bump issue and
   `release bump` writes the version and `Cargo.lock`, rotates `CHANGELOG.md`, closes the version's milestone and opens
   the pull request.
3. **The changelog is written by hand** in Keep a Changelog format, one bullet under `Unreleased` per pull request that
   changes `alloy/`, `core/`, `devtools/` or `extension/`, checked by `tools changelog check` and waived by the
   `skip-changelog` label. Generating it from commits waits for jaoppb/tools#300 (#495).
4. **A push to `main` that changes the version publishes it** (`.github/workflows/release.yml`): build the binaries,
   tag, create the GitHub Release. The tag is created only after every target built and was archived, and only that job
   can write to the repository.
5. **Binaries** ship for Linux x86_64 and arm64, macOS arm64 and Windows x86_64 as `.tar.gz` with a `.sha256`.
6. **The release build is an exception to [ADR-0029](0029-nix-flake-as-the-required-development-environment.md)**: it
   runs outside Nix, with the Rust version of `rust-toolchain.toml`, because a binary linked in the flake shell loads
   its libraries from `/nix/store`.

## Consequences

- Linux binaries need glibc 2.35 or later (Ubuntu 22.04) and the system's own Wayland or X11 libraries; they are not
  static, so `[release.package]` sets `static = false`.
- The Windows and macOS binaries are unsigned, and nothing is published to a package registry.
- `ci/release.sh check` (CI and `just gate`) fails when the version, the changelog and the closed milestones disagree.
- `release bump` updates `Cargo.lock` only; `fuzz/Cargo.lock` catches up on the next `cargo fuzz` build.
