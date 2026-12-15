# ADR-0029: A Nix Flake Is the Required Development Environment

- **Status**: Accepted (supersedes decisions 1 and 4 of
  [ADR-0025](0025-mise-as-the-source-of-truth-for-tool-versions.md))
- **Deciders**: Architecture Team
- **Date**: 2026-11-21

---

## Context and Problem Statement

ADR-0025 made `mise.toml` the source of truth for tool versions, with two gaps: the Rust toolchain lived in
`rust-toolchain.toml` instead, and native dependencies (the `winit`/`softbuffer` system libraries, the linker, a C
compiler) were not pinned at all. Several tools were `latest`, so two machines could run different versions. CI repeated
a per-job `jdx/mise-action` install. Issue #152 (epic #154) asks for one lockfile that pins everything.

## Decision

1. **A Nix flake (`flake.nix` + `flake.lock`) is the required environment** for building, testing and running Alloy on
   Linux and Apple Silicon macOS. `nix develop`, or direnv's `use flake` (`.envrc`), is the only setup path. mise is
   removed.
2. **Re-affirming ADR-0025 decision 2:** `rust-toolchain.toml` stays the one place the Rust channel is declared. The
   flake reads it through `oxalica/rust-overlay` (`fromRustupToolchainFile`) and adds `llvm-tools-preview`, so rustup
   users, IDEs and the Windows CI job agree with the flake.
3. **Tools** come from nixpkgs (`just`, `lefthook`, `cargo-deny`, `cargo-llvm-cov`, `cargo-geiger`, `cargo-fuzz`, `jq`)
   except `arch-lint-cli`, which the flake fetches as the pinned upstream static musl binary on x86_64-linux (the CI
   platform, where the source build costs about 1m49s cold; upstream ships no musl build for aarch64-linux) and builds
   from crates.io at the same pinned version elsewhere (it is not packaged), with the prebuilt hash taken from the
   release's `.sha256` asset and checked against GitHub's digest, and `rumdl`, which the flake fetches as the pinned
   upstream release binary (static musl on Linux), pinned by three per-platform hashes (x86_64/aarch64 Linux and aarch64
   Darwin): nixpkgs' `rumdl` is older than the version whose formatting CI enforces, and compiling it from source took
   about 10 minutes and 18 GB of RAM, which timed out the cold Markdown CI job. CI exercises only the x86_64-linux
   binary; the aarch64-linux and aarch64-darwin hashes were verified by hand with
   `nix store prefetch-file --hash-type sha256` (2026-11-22, v0.3.5). The bump procedure is a comment in `flake.nix`.
4. **Shells.** `default` carries every tool; `fuzz` carries a nightly toolchain and `cargo-fuzz`; slim shells
   (`markdown`, `rust`, `supply-chain`, `unsafe-audit`, `arch`, `coverage`) let each CI job pay only for its own tools.
   Every shell exports `ALLOY_DEV_SHELL`, which `just setup` checks. The `fuzz` shell's nightly comes from
   `selectLatestNightlyWith`, so a `nix flake update` cannot land on a nightly with a missing component.
5. **Two exceptions: Windows and Intel macOS.** Nix does not run natively on Windows, so the `windows-2022` CI job stays
   Nix-free (rustup reading `rust-toolchain.toml`) and Windows developers use WSL2 inside the flake. `x86_64-darwin` is
   not a supported system: Nixpkgs 26.11 dropped it (`nix flake check --all-systems` failed there with "Nixpkgs 26.11
   has dropped support for x86_64-darwin"), so the flake no longer declares it and Intel Macs have no supported path
   (#367). `justfile` recipes stay tool-agnostic; only `just setup` guards on Linux/macOS.
6. ADR-0025's decisions 3 (rumdl replaces prettier/markdownlint, no Node) and 5 (one-time reformat) stay in force.

## Consequences

- Positive: one lockfile for the compiler, tools and native libraries; each worktree gets an identical shell; CI jobs
  and local runs use the same environment.

- Negative: contributors on Linux and Apple Silicon macOS must install Nix; the first entry on aarch64-linux and macOS
  builds `arch-lint-cli` from source unless cached; `rumdl` and the x86_64-linux `arch-lint-cli` are downloaded
  binaries, so their hashes must be updated with each version bump; the Windows job is a second, rustup-based path that
  can drift from the flake.

- Cache budget: Actions allows 10 GB per repository, shared by the Nix store entries (one per shell and `flake.lock`
  generation) and the cargo `target/` caches. On a key miss, cache-nix-action v7 runs `nix store gc --max <cap>` just
  before saving (on a hit it neither collects nor saves); the garbage collector deletes dead paths in store-directory
  order, not oldest first. The nix-shell action therefore roots the shell with `nix develop --profile` after the
  restore, so only paths outside the current shell closure can be deleted (verified locally: the profile's closure
  equals the shell's, 3.25 GB for `rust`, and roots its `rustc`). The caps are `gc-max-store-size-linux: 4G` and
  `gc-max-store-size-macos: 3500M`, just above the largest cached closure (3.28 GB for `unsafe-audit`, 3.25 GB for
  `rust`, ~3.0 GB on macOS). Flake inputs are not rooted (nix#6895) and may be trimmed, then refetched. Measured on
  2026-11-22 with `gh cache list`, the cache was already at 11.3 GiB (limit 10 GiB) before the caps; #355 has the
  arithmetic and #357 tracks the total.

- sccache stays optional (supersedes the epic's original "mandatory sccache" decision, #154): #151 shipped it as an
  opt-in (`RUSTC_WRAPPER=sccache`, default shell only, no `build.rustc-wrapper`). The measurement below is bound to the
  pinned sccache **0.19.0**; follow-up #365 will re-measure on sccache ≥ 0.20.0.

  Measured by #347 on a second worktree against the bar of ≥30% faster and ≥80% cache hits (two sequences, n=1 per
  configuration per sequence, same commit, 16 cores, load average 10–77 in the first sequence and 40–56 in the second):

  - **`SCCACHE_BASEDIRS` was not testable for Rust.** In 0.19.0 it applies to C/C++ only; Rust support arrived in
    v0.20.0 (sccache#2918, sccache#3022), together with no longer hashing `CARGO_TARGET_DIR` (sccache#3050). So #347 is
    no evidence that basedirs fails for Rust.
  - **`--remap-path-prefix`** (confirmed on the `rustc` command line) did not help: the hit count stayed at 30/189
    (15.9%) with remap alone, basedirs alone and both together (basedirs was a no-op for Rust in 0.19.0, so these are
    effectively one configuration), and wall-clock was within noise of no sccache: warm runs 68.8–73.6 s against a
    single 71.3 s baseline in the quieter sequence; the other was too load-noisy to read.
  - **A shared `CARGO_TARGET_DIR`** makes a second worktree's no-op rebuild take 1.7–4.2 s, but its first build is
    within noise of baseline, and it is disqualified (single measurements): concurrent builds block on cargo's
    build-directory lock (a second build waited ~53 s), a `cargo clean` in one worktree wipes the others' artifacts (a
    62 s rebuild), and switching between divergent commits rebuilds the workspace (27–45 s).
  - Workspace crates built with incremental compilation are not cached by 0.19.0 (v0.20.0 adds
    `SCCACHE_ALLOW_INCREMENTAL`, sccache#2810, sccache#3020), nor are `bin`, `proc-macro` and `dylib` crates.

  Nothing made it default-on; CI keeps its per-job caches.

- Follow-ups: mold (#153) and sccache (#151, optional) add their packages to this flake; `arch-lint-cli` moves to 0.11
  with #155.

## Cache sharing and purge (#357)

- Shared entry: `rust`, `coverage`, `unsafe-audit`, `fuzz`, `supply-chain` and `arch` have near-identical closures
  (0.7–3.3 GB each), so on Linux they restore one `nix-Linux-toolchain-<hash>` entry (the nix-shell action's `entry`
  input). `rust-quality` is its only saver (`save: 'false'` elsewhere), and every reader declares `needs: rust-quality`,
  so none can start before the save and miss a key a toolchain change just wrote (#368). The action's rooting step
  (#355) roots `entry`, not the job's own shell, so on Linux the saver (restore-only jobs skip the step) realises and
  roots the `toolchain` shell: the union of the six closures, built from the shells' package lists so it cannot drift
  from them. Rooting the job's `rust` shell instead would let the GC evict the other five shells' paths from the shared
  entry. The union measures 4.19 GB (4,191,803,432 B) uncompressed, by `nix path-info --closure-size` on the rooted
  profile at `00a754c` (after #377 added `rustfmt` and `clippy`; 4.13 GB before), and is fully rooted, so the trim
  deletes nothing live; that is why the Linux GC cap is 5G rather than the 4G the bullet above states for per-shell
  entries. Markdown and `repo` keep their own small entries; macOS keeps its `rust` entry, saved by the macOS test job.
  Cache scoping already stops a pull request from poisoning `main`: a PR's entry is readable only by that PR's refs,
  while `main`'s entries are readable by all. Trade-off: a failing `rust-quality` leaves the entry unseeded, so a re-run
  is cold, and its cold run realises the extra closures once per flake change.
- Budget: one generation of every entry sums to 9.08 GiB (Nix 3.26 GiB, cargo `target/` 5.82 GiB), measured with
  `gh cache list` on PR #360, against the 10 GiB limit (it was 11.3 GiB before this change). About 0.9 GiB of headroom
  remains, and PR-scoped entries count too, so check this figure before adding a cache. Warm Linux restores cost 3–16 s
  more than with per-shell entries (extracting a 4.1 GB store at PR #360 (4.19 GB at 00a754c, after #377) instead of
  ~3.3 GB), while 11 jobs no longer save (9–24 s each).
- Cargo cache cuts (#361): one generation of every entry on `main` is 9.18 GiB (9.858 GB,
  `gh cache list --ref refs/heads/main --json key,sizeInBytes` on 2026-12-05, plus the 0.241 GB `nix-Linux-markdown`
  entry that the listing had already lost), of which cargo is 6.25 GB (5.82 GiB). An earlier 10.02 GiB figure counted a
  second `nix-Linux-repo` generation (0.89 GB) and is wrong. The goal is at most 9 GiB, with room for one PR's own Nix
  entry. Two changes. (1) The `cargo-cache` composite action makes a run on any ref but `main` (a pull request, a
  `workflow_dispatch` from a branch) restore through `actions/cache/restore@v6` and never save; only a run on `main`
  saves, so a PR no longer writes up to 6.25 GB of its own. (2) `quality`, `fault` and `geiger` (0.287, 0.339 and 0.192
  GB, 0.818 GB together) have no cargo cache at all: they only compile the crates, and restoring something else costs
  more than it saves (see the timings below). Windows `test` (1.189 GB) keeps only the registry and git db, not
  `target/`; a registry-only entry is small (the 276 registry crates in `Cargo.lock` are 41 MB of `.crate` files, so
  about 0.05 GB, budgeted at 0.10 GB). Arithmetic: 9.858 − 0.818 = 9.040 GB = 8.42 GiB with the Linux cut alone, and
  9.040 − (1.189 − 0.10) = 7.951 GB = 7.40 GiB with the Windows cut. The Linux cut already meets the 9 GiB target and
  the Windows cut is kept for the margin, not the need (it leaves room for a PR's 1.5 GB Nix entry). `cov` (0.83),
  `noengine` (0.48), `benchmark` (0.11), `cssconf` (0.11), `fuzz` (0.04), Linux `test` (1.889) and macOS `test` (0.78)
  are unchanged. The old `quality`, `fault`, `geiger` and Windows `test` entries are never restored again, so they age
  out after 7 days. To free the space sooner, delete them by id
  (`gh cache list --key Windows-cargo-mold-test- --json id,sizeInBytes`, then `gh cache delete <id>`), never by key:
  Windows `test` keeps its key, so deleting by key also removes the new registry-only entry.
- Cargo cut timings (#361): seconds from `gh run view --json jobs`, comparing the issue's baseline run 45062077815 (the
  Nix restore moves between 29 and 52 s from run to run, so the step that matters is shown beside the job total).
  Rejected designs, from PR #387 runs with an exact cache hit on the entry they restored: dropping `target/` from
  `fault`, `benchmark` and `cssconf` made them 13–37% slower than baseline, and a registry-only `noengine` 33%;
  restoring one shared 1.89 GB Linux `test` entry in `quality`, `fault` and `geiger` took 26–53 s per job to save less
  than that in build time: `fault` 54–66 s of restore plus test against 45 s with no cache hit on `main` (job totals 88,
  95, 100 and 110 s, up to +24% on the 89 s baseline), `quality` 44–62 s against 33–34 s, and `geiger` 164–218 s against
  138 s. Shipped design (run 47530453605, no cargo cache in those three jobs): `quality` 95 s (clippy step 49 s;
  baseline 115), `fault` 91 s (test step 54 s; baseline 89, +2%), `geiger` 188 s (`unsafe_audit.sh` 139 s; baseline
  246), Windows `test` 222 s (baseline 242; `cargo test` 143 s). Against a warm exact hit on `main` (run 46149620103:
  Windows `test` 145 s, `fault` 47 s) the Windows cut and the missing `fault` cache are slower, which is accepted for
  the 1.089 and 0.339 GB freed; the `quality` figure of that run (94 s) was a cache miss and is not a warm number.
  Single runs on shared runners vary by tens of percent, so these are evidence, not proof.
- Purge: `ci/purge_stale_nix_caches.sh` deletes, on `main`, every `nix-*` entry not ending in the current
  `flake.nix`/`flake.lock`/`rust-toolchain.toml` hash. It needs `actions: write`, which is granted per job, not per
  event, so it lives in the `purge-nix-cache` job that runs only on a push to `main` and only after every other job
  succeeded and only while its commit is still the head of `main`. Every job that a pull request can reach keeps
  `contents: read`.
