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

- sccache is default-on in the default devShell, opt-out only (supersedes the epic's original "mandatory sccache"
  decision, #154, and the "stays optional" outcome of #347): #151 shipped it as an opt-in, #347 measured sccache
  **0.19.0** and nothing cleared the bar, and #365 re-measured on **0.21.0** where it does. The default shell's
  `shellHook` runs `export RUSTC_WRAPPER="${RUSTC_WRAPPER-sccache}"`: `export RUSTC_WRAPPER=` (empty) opts out, any
  other value is kept. The other shells (CI) are untouched (in CI only `test`, `hook-benchmark` and `fuzz` keep a cargo
  cache, see below). There is no `build.rustc-wrapper` in `.cargo/config.toml`.

- sccache comes from the main `nixpkgs` input (#365), which provides 0.21.0 since #365 moved it to nixos-unstable
  `0e38b80`; #365 needs ≥ 0.20, so a `nixpkgs` bump must not take it back below that.

  Measured by #347 on 0.19.0 against the bar of ≥30% faster and ≥80% cache hits on a second worktree (30/189, 15.9% hits
  in every configuration; wall-clock within noise):

  - **`--remap-path-prefix`** did not help, and `SCCACHE_BASEDIRS` was a no-op for Rust before v0.20.0 (sccache#2918,
    sccache#3022).
  - **A shared `CARGO_TARGET_DIR`** is disqualified (single measurements): concurrent builds block on cargo's
    build-directory lock (a second build waited ~53 s), a `cargo clean` in one worktree wipes the others' artifacts (a
    62 s rebuild), and switching between divergent commits rebuilds the workspace (27–45 s).

  Measured by #365 on **0.21.0**, same method: two worktrees at the same commit (different paths), each with its own
  `target/`, a dedicated `SCCACHE_DIR` per configuration, `cargo test --workspace --no-run`, 16 cores shared with other
  agents' builds, n=1 per configuration per sequence. "Warm" is the second worktree with a new target dir; hits are out
  of 188 cacheable compiles (191 executed; the other three are not cacheable). The no-sccache baseline is the second
  worktree built without sccache; sequence 3 ran it twice, before and after. Load is the 1-minute average at the start
  and end of the run. This first table is the **local box** (16 cores, shared with other agents, load 1–73), so its
  wall-clock is noisy; a second table below re-runs the matrix on a quiet dedicated host.

  | Config (warm, second worktree)                        | Hits    | Seq 1 | Seq 2 | Seq 3 |
  | ----------------------------------------------------- | ------- | ----: | ----: | ----: |
  | baseline, no sccache                                  | n/a     | 172.5 s (load 17–43) | 100.7 s (46–40) | 90.4 s (1–44), then 59.0 s (54–43) |
  | plain sccache (new target dir)                        | 171/188 | 63.0 s (47–54) | 60.0 s (45–58) | 39.4 s (39–42) |
  | `SCCACHE_BASEDIRS` (both worktrees)                   | 188/188 | 57.7 s (46–55) | 57.1 s (50–58) | 38.2 s (43–58) |
  | `--remap-path-prefix` in `target.*.rustflags`         | 30/188  | 96.0 s (46–39) | 101.5 s (50–45) | not run |
  | `SCCACHE_BASEDIRS` + remap                            | 188/188 | 54.5 s (44–61) | 57.6 s (56–73) | not run |
  | `SCCACHE_ALLOW_INCREMENTAL`                           | 171/188 | 57.0 s (49–59) | 62.7 s (44–49) | not run |
  | `SCCACHE_ALLOW_INCREMENTAL` + BASEDIRS + remap        | 188/188 | 55.8 s (38–50) | 57.5 s (46–53) | not run |

  Reading it: with 0.21.0 plain sccache already clears the bar in every sequence (91% hits; 63–66% faster than the
  baseline in sequence 1, 40% in sequence 2, 56% and 33% against the two sequence 3 baselines), because sccache no
  longer hashes `CARGO_TARGET_DIR` (sccache#3050) and the dependencies' paths are the registry's, equal in every
  worktree. `SCCACHE_BASEDIRS` raises hits to 100% and is a few seconds faster, but it is read by the sccache *server*
  when it starts, so a long-lived server shared by several shells would keep the first shell's value; it is not set by
  default. Remap alone changes nothing (the remap argument differs per worktree), and `SCCACHE_ALLOW_INCREMENTAL` makes
  no measurable difference (171/188 either way), so neither is adopted. The cold first build in a worktree is not slower
  than the baseline (the first worktree, cold cache, took 94–102 s in sequence 2 against a 100.7 s baseline, and 60–66 s
  in sequence 3 against 59–90 s). The baselines vary a lot between runs (59–172 s) because of other agents' load, so
  read the hit rates first and the times with that in mind; the 188 → 171 gap is the workspace crates, whose path
  differs per worktree.

  Re-run on **arch-jhonny** (#365, quiet dedicated host: Intel Xeon E5-2680 v4 @ 2.40 GHz, 8 cores, 7 GB RAM, load about
  0.2 before the first build; the loads below are the builds' own `rustc` jobs, nothing else ran). Same method and
  commit (`d202785`), inside `nix develop` with sccache 0.21.0 and rustc 1.97.1, two sequences, baseline first, a fresh
  `SCCACHE_DIR` and target directories per configuration (cold build in worktree A, warm build in worktree B, "warm"
  being the figure compared), `cargo test --workspace --no-run`. The baseline is worktree B without sccache. In the
  `--remap-path-prefix` rows the argument is `--remap-path-prefix=<worktree>=/w`, so it differs per worktree and is
  hashed verbatim.

  | Config (warm, second worktree)                 | Hits    | Seq 1 | Seq 2 |
  | ---------------------------------------------- | ------- | ----: | ----: |
  | baseline, no sccache                           | n/a     | 57.0 s (load 4.8–8.5) | 53.1 s (18.9–14.8) |
  | plain sccache (new target dir)                 | 171/188 | 35.3 s (18.3–19.6) | 34.9 s (18.8–19.1) |
  | `SCCACHE_BASEDIRS` (both worktrees)            | 188/188 | 55.8 s (24.9–30.4) | 31.7 s (19.4–19.7) |
  | `--remap-path-prefix` in `target.*.rustflags`  | 30/188  | 80.5 s (27.6–29.2) | 56.5 s (17.7–17.9) |
  | `SCCACHE_BASEDIRS` + remap                     | 30/188  | 75.7 s (34.5–29.3) | 59.4 s (19.3–22.8) |
  | `SCCACHE_ALLOW_INCREMENTAL`                    | 171/188 | 39.5 s (21.3–21.2) | 41.2 s (19.7–24.0) |
  | incremental + `SCCACHE_BASEDIRS` + remap       | 30/188  | 57.9 s (17.7–18.9) | 89.8 s (24.1–28.1) |

  Plain sccache is 38% (sequence 1) and 34% (sequence 2) faster than the baseline with 91% hits, so it clears the bar of
  ≥30% faster and ≥80% hits on the quieter host too, and default-on stays. The cold first build is 58.9–61.5 s against a
  53.1–57.0 s baseline (about 7–8% slower, one cold build each), the price of filling the cache. The `SCCACHE_BASEDIRS`
  row is 100% hits and 31.7 s in sequence 2 but 55.8 s in sequence 1, where the load started at 25 from the previous
  build: one value is noise, so it is not a reason to set it by default. Every row with a remap argument is stuck at
  30/188 because that argument embeds the worktree path (unlike the local run, whose remap rows reached 188/188 with the
  path normalised); so remap, and anything combined with it, does not help here, and `SCCACHE_ALLOW_INCREMENTAL` again
  equals plain sccache (171/188, no gain).

- Follow-ups: mold (#153) and sccache (#151) add their packages to this flake; `arch-lint-cli` moves to 0.11 with #155.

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
  `fault`, `benchmark` and `cssconf` made them 13–37% slower than baseline, and a registry-only `noengine` 33%
  (superseded by #408, below, for `cssconf` and `noengine`, the `css-conformance` and `layering` entries); restoring one
  shared 1.89 GB Linux `test` entry in `quality`, `fault` and `geiger` took 26–53 s per job to save less than that in
  build time: `fault` 54–66 s of restore plus test against 45 s with no cache hit on `main` (job totals 88, 95, 100 and
  110 s, up to +24% on the 89 s baseline), `quality` 44–62 s against 33–34 s, and `geiger` 164–218 s against 138 s.
  Shipped design (run 47530453605, no cargo cache in those three jobs): `quality` 95 s (clippy step 49 s; baseline 115),
  `fault` 91 s (test step 54 s; baseline 89, +2%), `geiger` 188 s (`unsafe_audit.sh` 139 s; baseline 246), Windows
  `test` 222 s (baseline 242; `cargo test` 143 s). Against a warm exact hit on `main` (run 46149620103: Windows `test`
  145 s, `fault` 47 s) the Windows cut and the missing `fault` cache are slower, which is accepted for the 1.089 and
  0.339 GB freed; the `quality` figure of that run (94 s) was a cache miss and is not a warm number. Single runs on
  shared runners vary by tens of percent, so these are evidence, not proof.
- Purge: `ci/purge_stale_caches.sh` (`purge_stale_nix_caches.sh` before #405) deletes, on `main`, every `nix-*` entry
  not ending in the current `flake.nix`/`flake.lock`/`rust-toolchain.toml` hash, and every Linux and macOS cargo entry
  without it. It needs `actions: write`, which is granted per job, not per event, so it lives in the
  `purge-stale-caches` job that runs only on a push to `main` and only after every other job succeeded and only while
  its commit is still the head of `main`. Every job that a pull request can reach keeps `contents: read`. A prefix that
  has entries but none with the current hash fails the job and is left untouched, so hash inputs that drift apart cannot
  silently empty the cache (#405).

## Cargo cache keyed on the toolchain (#405)

- Failure: the cargo key hashed only `Cargo.lock`. #403 bumped `nixpkgs` (glibc 2.44-57 to 2.44-79) with the same rustc,
  so Cargo kept the build scripts in the restored `target/` as fresh, although their dynamic loader was the old glibc
  store path. Where that path was absent, re-running one (`tiny-xlib`, `x11-dl`) failed with "No such file or
  directory". `main` had an exact key hit, so it never saved a replacement. #403's own run passed: its pull request's
  Nix entry, seeded from that pull request's earlier one, still held the old store paths. sccache played no part, CI
  does not use it.

- Decision: the key is `<os>-cargo-mold-<job>-<toolchain hash>-<Cargo.lock hash>` and `restore-keys` stops after the
  toolchain hash, for every `cargo-cache` user. The toolchain hash covers `flake.nix`, `flake.lock` and
  `rust-toolchain.toml`, as the Nix entries' does.

- Trade-off: a change to any of the three files starts every cargo cache cold once, even if the toolchain did not move,
  and a pull request that changes them stays cold on every run, because only `main` saves. The previous generation would
  count against the 10 GiB budget, so the purge above removes it, after a `main` run in which every job passed.

- Cost of a cold cache, cache restore + `cargo check` + `cargo test` in seconds, warm on `main` (run 49535520617, exact
  hit) against cold on #407 (run 50969910401):

  | `test` job | Warm                | Cold               |
  | ---------- | ------------------- | ------------------ |
  | Linux      | 76 + 16 + 42 = 134  | 0 + 29 + 65 = 94   |
  | macOS      | 76 + 17 + 85 = 178  | 0 + 49 + 110 = 159 |

  One run each on shared runners, so this is evidence, not proof. It suggests that a cold start is cheap for `test` and
  that restoring its `target/` may cost more than it saves; #408 measured it (next section).

- Windows cargo entries are not purged: that checkout converts line endings, so `hashFiles` returns a different value
  there (the old `Cargo.lock` keys already showed it). They hold no `target/`, only the registry and git db, and age
  out.

## Restoring `target/` (#408)

- Method: one run (51124819699), 5 warm and 5 cold jobs per cargo-cached job (Windows: cold only) on the same commit.
  Warm restored `main`'s own entry (exact hit); cold restored nothing and timed `cargo fetch` separately. Nothing was
  saved. Raw timings, sizes and the workflow are in [the spike report](../reports/SPIKE-408-CARGO-CACHE.md).

- Rule: a job keeps `target/` only if the median warm total (restore + fetch + cargo steps) beats the median cold total
  by at least 15 s **and** at least 10%. Otherwise it has no cargo cache at all, neither `target/` nor `~/.cargo`. One
  exception is Windows, which keeps a registry-only `~/.cargo` because its downloads take 8–12 s. The other, added after
  measuring (#408 fixed the 15 s and 10% rule beforehand), is for tiny entries: an entry of at most 50 MB (0.5% of the
  budget) keeps `target/` whenever its median warm total is faster at all, because dropping it frees too little to
  matter.

- Results, median seconds, with the entry's size on `main`:

  | Job                | Warm (restore) | Cold | Saved     | Entry    | Decision       |
  | ------------------ | -------------: | ---: | --------: | -------: | -------------- |
  | `test`, Linux      |        99 (53) |  119 |  20 (17%) | 1.76 GiB | keep `target/` |
  | `test`, macOS      |       108 (24) |  156 |  48 (31%) | 0.73 GiB | keep `target/` |
  | `hook-benchmark`   |         20 (1) |   55 |  35 (64%) | 0.11 GiB | keep `target/` |
  | `coverage`         |        52 (18) |   51 | -1 (none) | 0.78 GiB | no cargo cache |
  | `layering`         |         23 (8) |   34 |  11 (32%) | 0.44 GiB | no cargo cache |
  | `css-conformance`  |          9 (2) |   15 |   6 (40%) | 0.10 GiB | no cargo cache |
  | `fuzz` (build)     |         25 (1) |   38 |  13 (34%) | 0.04 GiB | keep `target/` (tiny) |
  | `test`, Windows    |    not measured |  167 |   see below | no `target/` | stays only `~/.cargo` |

- Linux `test` is the closest call. Its restore took 44–65 s, and `check` + `test` were 39 s warm against 114 s cold
  (medians). A larger entry erases the gain: at the 76 s restore recorded under #405, warm would be about 122 s against
  119 s cold. Re-check when the entry passes 2 GiB or its median restore passes 58 s (58 s is 119 − 15 − 46 s of warm
  fetch and cargo steps; the matching size, about 1.9–2.1 GiB, is an estimate from two sizes).

- `fuzz` is the tiny-entry exception: its 42 MB entry (0.4% of the budget, about 25 MB more than a registry-only one)
  saves 13 s in each of the four matrix jobs (measured on `html_parse`).

- No registry-only cache for `coverage`, `layering` and `css-conformance`: the cold arm restored nothing, so "no cache"
  is what was measured. The `cargo fetch` step there is mostly `nix develop` starting, which every job pays: in the run
  log Cargo's first output comes 2.6–4.5 s into the cold Linux steps, and the index and download work then takes 0.8–1.9
  s (0.2–0.3 s for `fuzz-build`).

- This reverses part of #361's rejected designs: it rejected dropping `target/` from `cssconf` and a registry-only
  `noengine` (`layering`'s entry). The new numbers point the same way (both jobs are faster with `target/`, by 6 s and
  11 s); what changed is the rule: a saving under 15 s is not worth a cache entry over 50 MB, whatever its size.
  `coverage` saves nothing with its entry.

- Windows: `target/` stays dropped, as #361 decided, and `~/.cargo` stays cached, because its downloads took 8–12 s in
  the cold runs. It has no `target/` entry to restore, and seeding one could have evicted `main`'s entries. The nearest
  warm figure is `main` run 46149620103 before #361 (restore 36 + check 16 + test 70 = 122 s, one run, another commit).
  Against today's cold `check` + `test` median of 151 s plus a restore of about 3 s for the registry entry, `target/`
  was about 32 s faster. So the reason to keep it dropped is the budget, not speed.

- `quality`, `fault` and `geiger` keep no cargo cache (#361); they were not re-measured.

- Budget: `main` holds 7,821,841,653 B (7.28 GiB), and the repository held 10.59 GiB at that moment, because pull
  request entries count too (`refs/pull/410/merge`, 3.31 GiB). Dropping the `cov`, `noengine` and `cssconf` entries
  (1.42 GB) leaves about 6.0 GiB on `main`, and about 9.3 GiB with the same pull request open.
  `ci/purge_stale_caches.sh` will not free these three entries, which still carry the current toolchain hash: they age
  out after 7 days without a read, or get deleted by id (the command is in the #361 bullet above). Restoring the Windows
  `target/` (1.19 GB when it had one) would fit `main` alone, but with that pull request open it would put the
  repository at about 10.4 GiB, over the limit.

- Limits: warm is the best case for `target/` (same `Cargo.lock`, fresh entry), so partial hits can only weaken it. A
  registry-only cache was not measured in this run; #361 measured it for `noengine` (33% slower than its baseline).

- This records the decision only. [PR #415](https://github.com/jaoppb/alloy/pull/415)
  ([#413](https://github.com/jaoppb/alloy/issues/413)) applied the `ci.yml` change, in its own pull request.
