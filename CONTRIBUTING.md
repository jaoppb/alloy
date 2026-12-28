# Contributing to Alloy

Thanks for taking the time to contribute. Alloy is a Rust + Rhai browser engine built around strict architectural
contracts (ADRs), so most of what makes a change mergeable is mechanical — the checklist below gets you through it on
the first pass.

For AI coding agents (Claude Code, Gemini CLI, or otherwise): **read [`CLAUDE.md`](CLAUDE.md) first.** It is the
canonical, continuously-updated source of architecture rules, coding standards, and lessons learned from past review
cycles. This document covers the human-facing workflow around it.

## Before You Start

- Skim [`docs/adr/README.md`](docs/adr/README.md) for the architectural decisions already made — most "why is it built
  this way" questions are answered there.
- Skim [`docs/requirements/`](docs/requirements/) (`PRD-*.md`) for the product requirements a subsystem must satisfy.
- Check open issues and pull requests before starting non-trivial work, to avoid duplicating effort.

## Development Setup

```bash
git clone https://github.com/jaoppb/alloy.git
cd alloy
# Prerequisite: Nix with flakes enabled (`experimental-features = nix-command flakes`),
# https://nixos.org/download. Windows: develop inside WSL2 (ADR-0029).
nix develop  # required on Linux and Apple Silicon macOS; Intel Macs are unsupported (or `direnv allow`; review `flake.nix` changes before entering the directory): every tool, the Rust toolchain, native libraries
just setup   # checks you are in the flake shell, installs the git hooks
```

### Git LFS

The fonts under `core/graphics/tests/data/fonts/` are stored in [Git LFS](https://git-lfs.com/). The flake shell
provides the `git-lfs` binary but not its Git configuration; run `git lfs install` once, then fetch the files with
`git lfs pull`. Without that first step `git lfs pull` skips the checkout and still exits 0.

- **Without `git-lfs`** those files are small text pointers. `cargo test` and `just gate` still pass, because no test
  reads them. `cargo bench -p graphics --bench draw_text` prints that the font is missing and measures nothing.
- **Hooks.** `git-lfs` installs its own `post-checkout`, `post-commit`, `post-merge` and `pre-push` hooks the first time
  it works in a clone. `lefthook install` (run by `just setup`) renames that `pre-push` to `pre-push.old` and installs
  its own, which runs `git lfs pre-push` before the checks in `lefthook.yml`, so fonts are still uploaded. The three
  `post-*` hooks stay as they are. Running `git lfs install` afterwards reports that `pre-push` already exists and exits
  2, but it has already written the configuration `git lfs pull` needs; leave the hook.
- A clone that already has the `git-lfs` `pre-push` hook, and not Lefthook's, rejects a push made without `git-lfs` on
  the `PATH`: push from the flake shell.

The default flake shell also turns `sccache` on (`RUSTC_WRAPPER=sccache`): a second worktree reuses the first one's
compiled dependencies (#365 measured 171/188 hits and 33–66% faster on sccache 0.21.0 on a shared box, and 34–38% faster
on a quiet 8-core host). Opt out with `export RUSTC_WRAPPER=` (empty). Give each worktree its own `target/`; see
`CLAUDE.md` and ADR-0029.

`just` (no arguments) lists every available recipe. The two you'll use constantly:

```bash
just gate                       # (inside the flake shell) full local quality gate — mirrors CI exactly
just run --script <path>        # run the alloy binary against a .rhai script
```

## Workflow

1. **Branch from `main`.** Use a descriptive branch name (`feat/…`, `fix/…`, `docs/…`, `refactor/…`).

2. **Follow the architecture.** Every crate is layered `domain/` → `application/` → `infrastructure/` (dependencies
   point inward only); domain crates never depend on `rhai` directly. See the "Architecture" section of `CLAUDE.md` for
   the full crate map and layering rules.

3. **Write to the coding standard.** Clean Code as the baseline, Object Calisthenics as the mechanically-enforced subset
   (no naked primitives, no naked `Vec`/`HashMap`, no `else`, one level of indentation per function, no
   `unwrap`/`expect`/`panic!` on a reachable path, and more — see `CLAUDE.md`). Clippy runs with `-D warnings` — a
   clippy warning is a build failure, not a suggestion.

4. **Add or update tests** for any behavior change. `core/engine`, `core/runtime/rhai`, and `core/dom` are the reference
   for what "well-tested" looks like in this codebase.

5. **New architectural decision?** Add an ADR under `docs/adr/` (MADR format) plus a row in `docs/adr/README.md`,
   **in the same PR as the code it justifies** — not as a follow-up after review asks for it.

6. **Run the gate before pushing:**

    ```bash
    just gate
    ```

   This mirrors CI: `fmt-check`, `clippy -D warnings`, `check`, `test`, `cargo-deny`, coverage, `arch-lint`, and the
   `no-engine` dependency check. Git hooks (via [Lefthook](https://lefthook.dev/)) run a subset of this automatically on
   `pre-commit`/`pre-push`, but a full `just gate` catches everything before you open the PR.

7. **Format Markdown.** Any `.md` file you touch should pass `rumdl fmt` (config in `.rumdl.toml`) — the pre-commit hook
   rewrites it for you if you forget, but running it yourself avoids an extra commit.

## Commit Messages

Use a short, imperative summary line (`feat(dom): add first-class AttributeMap`, `fix(css): …`, `docs(adr): …`).
Conventional-commit-style prefixes (`feat`, `fix`, `docs`, `refactor`, `test`, `chore`) matching the crate/area touched
are preferred, matching the existing commit history.

## Opening a Pull Request

- Fill out the [pull request template](.github/pull_request_template.md) — in particular, the test plan.
- If it changes `alloy/`, `core/`, `devtools/` or `extension/`, add one bullet under `Unreleased` in
  [`CHANGELOG.md`](CHANGELOG.md), ending `(#issue, #PR)`. A change nobody can notice (a refactor, a test) takes the
  `skip-changelog` label instead.
- Keep the PR focused on one logical change. Large or stacked work should be split into reviewable increments.
- Make sure `just gate` is green and CI passes before requesting review.
- Link the issue the PR closes, if any (`Closes #123`).

## Reporting Bugs and Requesting Features

Use the issue templates under **New Issue** — a [bug report](.github/ISSUE_TEMPLATE/bug_report.yml) or a
[feature request](.github/ISSUE_TEMPLATE/feature_request.yml). See [`SECURITY.md`](SECURITY.md) instead if you're
reporting a security vulnerability — do not open a public issue for those.

Issues carry one `type:*` label (the issue forms set it), an `area:*` label that follows the crate map, a release
milestone (`vX.Y.Z`) and, unless they are an `epic`, an open parent issue. The maintainers assign the rest while
triaging. Labels, milestones and merge settings are declared in [`tools.toml`](tools.toml) and checked by
[`jaoppb/tools`](https://github.com/jaoppb/tools), which the flake shell provides:

```bash
just issues-check   # audit issues: type, area, milestone, parent, pending label migrations (needs `gh auth login`)
just repo-check     # compare GitHub labels, milestones and merge settings with tools.toml
just config-check   # tools.toml parses and needs no schema migration
```

To add a label or milestone, edit `tools.toml`; `just repo-sync` applies it and is run by a maintainer.

Issue state is also shown on the [Alloy GitHub Project](https://github.com/users/jaoppb/projects/8). Move your card to
In progress when you start; the `[workflow]` rules in `tools.toml` derive the rest (Backlog, Ready, In review once a
pull request links, Done) from labels, milestone, blocked-by links, parent and linked pull requests, and epic cards stay
where they are. A maintainer runs `just project-cards-check` (writes nothing) and `just project-cards-sync` locally.

## Releasing

For maintainers ([ADR-0030](docs/adr/0030-releases-are-cut-by-jaoppb-tools-and-published-from-main.md)). `main` carries
the last released version. A milestone `vX.Y.Z` is ready when it has no open issues or pull requests other than the bump
itself.

1. `just release-issue minor` files the bump issue (`major`, `patch` or `X.Y.Z` work too). A patch release needs its
   `vX.Y.Z` milestone declared in `tools.toml` and applied with `just repo-sync` first.
2. In a clean checkout of `main`: `just release-bump minor --issue <n>` (`--dry-run` first to check). It bumps the
   version, rotates the changelog, closes the milestone in `tools.toml` and opens the pull request.
3. Run `just repo-sync` to close the milestone on GitHub; until then the Tools workflow is red on the pull request.
4. **Merging the pull request publishes the release**: the Release workflow builds the binaries, tags the commit and
   creates the GitHub Release from the changelog section.

If the workflow fails, run it by hand (`gh workflow run release.yml -f tag=vX.Y.Z -f ref=<merge commit>`). It never
moves an existing tag, and re-uploads the files of an existing release.

A release also attaches the source of `wayland-protocols-plasma` at the locked version, whose blur protocol is LGPL
([ADR-0038](docs/adr/0038-the-lgpl-blur-protocol-and-the-objc2-note-in-released-binaries.md)); it fails, before the tag,
when the crate cannot be downloaded from crates.io with the checksum in `Cargo.lock`.

Each archive carries the licence notices of the third-party code in its binary (`ci/third_party_notices.sh`). A new
dependency needs nothing when its package ships its licence text. When `just release-check` says one is missing, add the
text its upstream repository publishes to `ci/licenses/` and name it in `ci/licenses/overrides.txt`, as
`<crate>@<version>` when another version of the crate ships its own. A licence the script does not know needs its
identifying phrase in the script, after the review `deny.toml` asks for.

## License

Alloy is licensed under the [Mozilla Public License 2.0](LICENSE). Contributions are accepted under the same license
(inbound = outbound): by submitting one, you agree to license it under MPL-2.0. A new crate declares it with
`license.workspace = true`.

## Code of Conduct

This project follows the [Contributor Covenant](CODE_OF_CONDUCT.md). By participating, you're expected to uphold it.

## Questions

See [`SUPPORT.md`](SUPPORT.md) for where to ask for help.
