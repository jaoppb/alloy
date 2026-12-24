# Spike #408: does restoring `target/` pay off in CI?

Raw data behind the decision in [ADR-0029](../adr/0029-nix-flake-as-the-required-development-environment.md) ("Restoring
`target/`"). Measured on 2026-12-22.

## Method

- Workflow run [51124819699](https://github.com/jaoppb/alloy/actions/runs/51124819699), commit `11df56d` (`17c2ffe` plus
  only the temporary workflow below), on the throwaway branch `measure/408`, deleted afterwards. 75 jobs, all green.
- **Warm** restores `main`'s own entry with `actions/cache/restore` (`fail-on-cache-miss`, so every warm job was an
  exact key hit). **Cold** restores no cache. Both time `cargo fetch --target <host>` on its own.
- Every job restores its Nix store as CI does. No step saves a cache: no save line in the run log, and
  `gh cache list --ref refs/heads/measure/408` was empty.
- Total = restore + fetch + the job's cargo steps, in whole seconds from `gh run view --json jobs`. Nix setup and
  checkout are the same in both arms and are left out.
- 5 runs per arm (Windows: cold only), `max-parallel: 2` per job, on shared GitHub runners.

## Limits

- Warm is the best case for `target/`: same toolchain hash and `Cargo.lock`, and an entry saved about half an hour
  earlier from a cold build. Partial hits after a `Cargo.lock` change, and entries that grew through `restore-keys`,
  were not measured.
- Cold is no cache at all, and includes `cargo fetch` of every dependency of the host target. That step is mostly
  `nix develop` starting: in the cold Linux jobs Cargo's first output comes 2.6–4.5 s into it, and the index and
  download work then takes 0.8–1.9 s (0.2–0.3 s for `fuzz-build`); on Windows it takes 8–12 s. A registry-only cache
  ("only `~/.cargo`") was not measured in this run.
- `fuzz-build` times `cargo fuzz build html_parse` only, not the 10-minute fuzzing.

## Crates compiled per job

Count of `Compiling` lines in the log; identical in all 5 runs of an arm. In `test-linux` the 17 warm ones are the
workspace crates, which Cargo rebuilds after a fresh checkout.

| Job | Warm | Cold |
| --- | ---: | ---: |
| `test-linux` | 17 | 212 |
| `test-macos` | 17 | 167 |
| `test-windows` | n/a | 153 |
| `coverage` | 8 | 110 |
| `layering` | 12 | 33 |
| `css-conformance` | 7 | 27 |
| `hook-benchmark` | 2 | 70 |
| `fuzz-build` | 7 | 26 |

## Cache entries on `main`

`gh cache list`, taken right after the run (entries saved by the `main` run at `d9807ab`).

| Entry | Bytes | GiB |
| --- | ---: | ---: |
| `Linux-cargo-mold-test` | 1,893,432,670 | 1.76 |
| `nix-Linux-toolchain` | 1,547,533,486 | 1.44 |
| `nix-Linux-repo` | 895,986,072 | 0.83 |
| `nix-macOS-rust` | 862,942,563 | 0.80 |
| `Linux-cargo-mold-cov` | 833,164,992 | 0.78 |
| `macOS-cargo-mold-test` | 785,338,604 | 0.73 |
| `Linux-cargo-mold-noengine` | 476,612,806 | 0.44 |
| `nix-Linux-markdown` | 242,020,040 | 0.23 |
| `Linux-cargo-mold-benchmark` | 114,674,153 | 0.11 |
| `Linux-cargo-mold-cssconf` | 110,431,008 | 0.10 |
| `Linux-cargo-mold-fuzz` | 42,281,663 | 0.04 |
| `Windows-cargo-mold-test` | 17,423,596 | 0.02 |
| **Total** | 7,821,841,653 | 7.28 |

At the same moment `refs/pull/410/merge` held four Nix entries of its own, 3,554,408,782 B (3.31 GiB), so the repository
listed 10.59 GiB, over the 10 GiB budget.

## Per-run timings

Seconds. Job ids belong to run 51124819699.

### `test-linux`

| Arm | Run | Job id | Restore | Fetch | `check` | `test` | Total |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| warm | 1 | 157879677259 | 53 | 7 | 4 | 40 | 104 |
| warm | 2 | 157879676707 | 65 | 4 | 2 | 35 | 106 |
| warm | 3 | 157879678500 | 46 | 7 | 3 | 36 | 92 |
| warm | 4 | 157879677644 | 54 | 4 | 2 | 36 | 96 |
| warm | 5 | 157879677450 | 44 | 11 | 5 | 39 | 99 |
| cold | 1 | 157879677377 | 0 | 5 | 33 | 81 | 119 |
| cold | 2 | 157879677560 | 0 | 6 | 35 | 89 | 130 |
| cold | 3 | 157879676981 | 0 | 3 | 28 | 74 | 105 |
| cold | 4 | 157879677280 | 0 | 4 | 30 | 73 | 107 |
| cold | 5 | 157879677661 | 0 | 5 | 35 | 86 | 126 |

### `test-macos`

| Arm | Run | Job id | Restore | Fetch | `check` | `test` | Total |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| warm | 1 | 157879676254 | 29 | 10 | 8 | 79 | 126 |
| warm | 2 | 157879676592 | 26 | 7 | 6 | 70 | 109 |
| warm | 3 | 157879676328 | 13 | 5 | 5 | 50 | 73 |
| warm | 4 | 157879676933 | 20 | 8 | 7 | 65 | 100 |
| warm | 5 | 157879676796 | 24 | 9 | 7 | 68 | 108 |
| cold | 1 | 157879676647 | 0 | 8 | 39 | 109 | 156 |
| cold | 2 | 157879676805 | 0 | 9 | 51 | 143 | 203 |
| cold | 3 | 157879677005 | 0 | 11 | 48 | 136 | 195 |
| cold | 4 | 157879676443 | 0 | 7 | 40 | 101 | 148 |
| cold | 5 | 157879676584 | 0 | 7 | 35 | 83 | 125 |

### `test-windows`

| Arm | Run | Job id | Restore | Fetch | `check` | `test` | Total |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| cold | 1 | 157879675582 | 0 | 14 | 36 | 115 | 165 |
| cold | 2 | 157879676424 | 0 | 12 | 44 | 143 | 199 |
| cold | 3 | 157879676505 | 0 | 13 | 42 | 142 | 197 |
| cold | 4 | 157879676311 | 0 | 18 | 35 | 114 | 167 |
| cold | 5 | 157879676545 | 0 | 12 | 28 | 96 | 136 |

### `layering`

| Arm | Run | Job id | Restore | Fetch | `engine` | `dom` | `css` | `html` | `network` | `window` | Total |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| warm | 1 | 157879676663 | 6 | 4 | 1 | 1 | 6 | 1 | 0 | 1 | 20 |
| warm | 2 | 157879676498 | 9 | 5 | 0 | 1 | 10 | 1 | 1 | 0 | 27 |
| warm | 3 | 157879676400 | 10 | 4 | 0 | 1 | 6 | 1 | 1 | 0 | 23 |
| warm | 4 | 157879676794 | 6 | 5 | 2 | 1 | 9 | 1 | 1 | 1 | 26 |
| warm | 5 | 157879676305 | 8 | 4 | 1 | 0 | 6 | 1 | 0 | 1 | 21 |
| cold | 1 | 157879676229 | 0 | 6 | 1 | 5 | 22 | 6 | 2 | 1 | 43 |
| cold | 2 | 157879676332 | 0 | 4 | 0 | 4 | 14 | 3 | 2 | 1 | 28 |
| cold | 3 | 157879676276 | 0 | 5 | 1 | 4 | 17 | 4 | 2 | 1 | 34 |
| cold | 4 | 157879676595 | 0 | 5 | 1 | 4 | 17 | 3 | 2 | 1 | 33 |
| cold | 5 | 157879676302 | 0 | 6 | 0 | 5 | 22 | 5 | 2 | 1 | 41 |

### `css-conformance`

| Arm | Run | Job id | Restore | Fetch | `css` | `html` | Total |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| warm | 1 | 157879676526 | 1 | 5 | 3 | 0 | 9 |
| warm | 2 | 157879676573 | 2 | 5 | 2 | 1 | 10 |
| warm | 3 | 157879677129 | 2 | 3 | 2 | 0 | 7 |
| warm | 4 | 157879676594 | 4 | 5 | 1 | 0 | 10 |
| warm | 5 | 157879677302 | 2 | 4 | 2 | 1 | 9 |
| cold | 1 | 157879676339 | 0 | 4 | 8 | 3 | 15 |
| cold | 2 | 157879676606 | 0 | 5 | 9 | 4 | 18 |
| cold | 3 | 157879676921 | 0 | 4 | 8 | 3 | 15 |
| cold | 4 | 157879676657 | 0 | 5 | 12 | 4 | 21 |
| cold | 5 | 157879677298 | 0 | 4 | 8 | 3 | 15 |

### `hook-benchmark`

| Arm | Run | Job id | Restore | Fetch | `hook_benchmark.sh` | Total |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| warm | 1 | 157879677127 | 1 | 4 | 16 | 21 |
| warm | 2 | 157879677503 | 1 | 4 | 15 | 20 |
| warm | 3 | 157879677489 | 1 | 4 | 15 | 20 |
| warm | 4 | 157879677317 | 2 | 4 | 16 | 22 |
| warm | 5 | 157879676659 | 2 | 3 | 15 | 20 |
| cold | 1 | 157879677444 | 0 | 5 | 64 | 69 |
| cold | 2 | 157879677603 | 0 | 6 | 63 | 69 |
| cold | 3 | 157879677733 | 0 | 4 | 50 | 54 |
| cold | 4 | 157879677586 | 0 | 5 | 48 | 53 |
| cold | 5 | 157879676482 | 0 | 5 | 50 | 55 |

### `fuzz-build`

| Arm | Run | Job id | Restore | Fetch | `fuzz build` | Total |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| warm | 1 | 157879676804 | 2 | 4 | 18 | 24 |
| warm | 2 | 157879676714 | 2 | 3 | 17 | 22 |
| warm | 3 | 157879676517 | 1 | 5 | 24 | 30 |
| warm | 4 | 157879676675 | 1 | 5 | 23 | 29 |
| warm | 5 | 157879676916 | 1 | 5 | 19 | 25 |
| cold | 1 | 157879676451 | 0 | 4 | 28 | 32 |
| cold | 2 | 157879676511 | 0 | 4 | 37 | 41 |
| cold | 3 | 157879676590 | 0 | 5 | 36 | 41 |
| cold | 4 | 157879676747 | 0 | 4 | 34 | 38 |
| cold | 5 | 157879676727 | 0 | 4 | 29 | 33 |

### `coverage`

| Arm | Run | Job id | Restore | Fetch | `engine` | `css+network+window+html` | Total |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| warm | 1 | 157879676523 | 18 | 4 | 3 | 19 | 44 |
| warm | 2 | 157879676273 | 20 | 6 | 4 | 24 | 54 |
| warm | 3 | 157879676226 | 18 | 6 | 4 | 32 | 60 |
| warm | 4 | 157879676561 | 15 | 6 | 3 | 26 | 50 |
| warm | 5 | 157879676636 | 17 | 6 | 3 | 26 | 52 |
| cold | 1 | 157879676264 | 0 | 5 | 1 | 52 | 58 |
| cold | 2 | 157879676521 | 0 | 4 | 1 | 44 | 49 |
| cold | 3 | 157879676719 | 0 | 5 | 2 | 42 | 49 |
| cold | 4 | 157879676403 | 0 | 5 | 1 | 45 | 51 |
| cold | 5 | 157879676767 | 0 | 5 | 2 | 47 | 54 |

## Temporary workflow

Kept here so the measurement can be repeated; it was never merged.

```yaml
# Temporary measurement workflow for #408. Restore-only: saves no cache. Never merged.
name: Measure 408

on:
  push:
    branches: [measure/408]

permissions: {}

env:
  CARGO_TERM_COLOR: always
  RUST_BACKTRACE: 1

jobs:
  test-linux:
    name: test-linux (${{ matrix.arm }} ${{ matrix.rep }})
    runs-on: ubuntu-24.04
    timeout-minutes: 30
    permissions:
      contents: read
    strategy:
      fail-fast: false
      max-parallel: 2
      matrix:
        rep: [1, 2, 3, 4, 5]
        arm: [warm, cold]
    defaults:
      run:
        shell: nix develop .#rust --command bash -eo pipefail {0}
    steps:
      - uses: actions/checkout@v7
      - uses: ./.github/actions/nix-shell
        with:
          shell: rust
          entry: toolchain
          save: 'false'
      - name: 'T:restore'
        if: matrix.arm == 'warm'
        uses: actions/cache/restore@v6
        with:
          path: |
            ~/.cargo/registry/index/
            ~/.cargo/registry/cache/
            ~/.cargo/git/db/
            target/
          key: ${{ runner.os }}-cargo-mold-test-${{ hashFiles('flake.nix', 'flake.lock', 'rust-toolchain.toml') }}-${{ hashFiles('**/Cargo.lock') }}
          fail-on-cache-miss: true
      - name: 'T:fetch'
        run: |
          cargo fetch --target "$(rustc -vV | sed -n 's/^host: //p')"
      - name: 'T:run1'
        run: cargo check --workspace --all-targets
      - name: 'T:run2'
        run: cargo test --workspace --all-features

  test-macos:
    name: test-macos (${{ matrix.arm }} ${{ matrix.rep }})
    runs-on: macos-15
    timeout-minutes: 30
    permissions:
      contents: read
    strategy:
      fail-fast: false
      max-parallel: 2
      matrix:
        rep: [1, 2, 3, 4, 5]
        arm: [warm, cold]
    defaults:
      run:
        shell: nix develop .#rust --command bash -eo pipefail {0}
    steps:
      - uses: actions/checkout@v7
      - uses: ./.github/actions/nix-shell
        with:
          shell: rust
          entry: rust
          save: 'false'
      - name: 'T:restore'
        if: matrix.arm == 'warm'
        uses: actions/cache/restore@v6
        with:
          path: |
            ~/.cargo/registry/index/
            ~/.cargo/registry/cache/
            ~/.cargo/git/db/
            target/
          key: ${{ runner.os }}-cargo-mold-test-${{ hashFiles('flake.nix', 'flake.lock', 'rust-toolchain.toml') }}-${{ hashFiles('**/Cargo.lock') }}
          fail-on-cache-miss: true
      - name: 'T:fetch'
        run: |
          cargo fetch --target "$(rustc -vV | sed -n 's/^host: //p')"
      - name: 'T:run1'
        run: cargo check --workspace --all-targets
      - name: 'T:run2'
        run: cargo test --workspace --all-features

  test-windows:
    name: test-windows (${{ matrix.arm }} ${{ matrix.rep }})
    runs-on: windows-2022
    timeout-minutes: 30
    permissions:
      contents: read
    strategy:
      fail-fast: false
      max-parallel: 2
      matrix:
        rep: [1, 2, 3, 4, 5]
        arm: [cold]
    defaults:
      run:
        shell: bash -eo pipefail {0}
    steps:
      - uses: actions/checkout@v7
      - run: rustup show active-toolchain
      - name: 'T:fetch'
        run: |
          cargo fetch --target "$(rustc -vV | sed -n 's/^host: //p')"
      - name: 'T:run1'
        run: cargo check --workspace --all-targets
      - name: 'T:run2'
        run: cargo test --workspace --all-features

  layering:
    name: layering (${{ matrix.arm }} ${{ matrix.rep }})
    runs-on: ubuntu-24.04
    timeout-minutes: 30
    permissions:
      contents: read
    strategy:
      fail-fast: false
      max-parallel: 2
      matrix:
        rep: [1, 2, 3, 4, 5]
        arm: [warm, cold]
    defaults:
      run:
        shell: nix develop .#rust --command bash -eo pipefail {0}
    steps:
      - uses: actions/checkout@v7
      - uses: ./.github/actions/nix-shell
        with:
          shell: rust
          entry: toolchain
          save: 'false'
      - name: 'T:restore'
        if: matrix.arm == 'warm'
        uses: actions/cache/restore@v6
        with:
          path: |
            ~/.cargo/registry/index/
            ~/.cargo/registry/cache/
            ~/.cargo/git/db/
            target/
          key: ${{ runner.os }}-cargo-mold-noengine-${{ hashFiles('flake.nix', 'flake.lock', 'rust-toolchain.toml') }}-${{ hashFiles('**/Cargo.lock') }}
          fail-on-cache-miss: true
      - name: 'T:fetch'
        run: |
          cargo fetch --target "$(rustc -vV | sed -n 's/^host: //p')"
      - name: 'T:run1'
        run: cargo build -p engine --all-features
      - name: 'T:run2'
        run: cargo test -p dom --no-default-features
      - name: 'T:run3'
        run: cargo test -p css --no-default-features
      - name: 'T:run4'
        run: cargo test -p html --no-default-features
      - name: 'T:run5'
        run: cargo test -p network --no-default-features
      - name: 'T:run6'
        run: cargo test -p window --no-default-features

  css-conformance:
    name: css-conformance (${{ matrix.arm }} ${{ matrix.rep }})
    runs-on: ubuntu-24.04
    timeout-minutes: 30
    permissions:
      contents: read
    strategy:
      fail-fast: false
      max-parallel: 2
      matrix:
        rep: [1, 2, 3, 4, 5]
        arm: [warm, cold]
    defaults:
      run:
        shell: nix develop .#rust --command bash -eo pipefail {0}
    steps:
      - uses: actions/checkout@v7
      - uses: ./.github/actions/nix-shell
        with:
          shell: rust
          entry: toolchain
          save: 'false'
      - name: 'T:restore'
        if: matrix.arm == 'warm'
        uses: actions/cache/restore@v6
        with:
          path: |
            ~/.cargo/registry/index/
            ~/.cargo/registry/cache/
            ~/.cargo/git/db/
            target/
          key: ${{ runner.os }}-cargo-mold-cssconf-${{ hashFiles('flake.nix', 'flake.lock', 'rust-toolchain.toml') }}-${{ hashFiles('**/Cargo.lock') }}
          fail-on-cache-miss: true
      - name: 'T:fetch'
        run: |
          cargo fetch --target "$(rustc -vV | sed -n 's/^host: //p')"
      - name: 'T:run1'
        run: cargo test -p css --test manifest_runner
      - name: 'T:run2'
        run: cargo test -p html --test manifest_runner

  hook-benchmark:
    name: hook-benchmark (${{ matrix.arm }} ${{ matrix.rep }})
    runs-on: ubuntu-24.04
    timeout-minutes: 30
    permissions:
      contents: read
    strategy:
      fail-fast: false
      max-parallel: 2
      matrix:
        rep: [1, 2, 3, 4, 5]
        arm: [warm, cold]
    defaults:
      run:
        shell: nix develop .#rust --command bash -eo pipefail {0}
    steps:
      - uses: actions/checkout@v7
      - uses: ./.github/actions/nix-shell
        with:
          shell: rust
          entry: toolchain
          save: 'false'
      - name: 'T:restore'
        if: matrix.arm == 'warm'
        uses: actions/cache/restore@v6
        with:
          path: |
            ~/.cargo/registry/index/
            ~/.cargo/registry/cache/
            ~/.cargo/git/db/
            target/
          key: ${{ runner.os }}-cargo-mold-benchmark-${{ hashFiles('flake.nix', 'flake.lock', 'rust-toolchain.toml') }}-${{ hashFiles('**/Cargo.lock') }}
          fail-on-cache-miss: true
      - name: 'T:fetch'
        run: |
          cargo fetch --target "$(rustc -vV | sed -n 's/^host: //p')"
      - name: 'T:run1'
        run: ci/hook_benchmark.sh

  fuzz-build:
    name: fuzz-build (${{ matrix.arm }} ${{ matrix.rep }})
    runs-on: ubuntu-24.04
    timeout-minutes: 30
    permissions:
      contents: read
    strategy:
      fail-fast: false
      max-parallel: 2
      matrix:
        rep: [1, 2, 3, 4, 5]
        arm: [warm, cold]
    env:
      RUSTFLAGS: -C link-arg=-fuse-ld=mold
    defaults:
      run:
        shell: nix develop .#fuzz --command bash -eo pipefail {0}
    steps:
      - uses: actions/checkout@v7
      - uses: ./.github/actions/nix-shell
        with:
          shell: fuzz
          entry: toolchain
          save: 'false'
      - name: 'T:restore'
        if: matrix.arm == 'warm'
        uses: actions/cache/restore@v6
        with:
          path: |
            ~/.cargo/registry/index/
            ~/.cargo/registry/cache/
            fuzz/target/
          key: ${{ runner.os }}-cargo-mold-fuzz-${{ hashFiles('flake.nix', 'flake.lock', 'rust-toolchain.toml') }}-${{ hashFiles('**/Cargo.lock') }}
          fail-on-cache-miss: true
      - name: 'T:fetch'
        run: |
          cargo fetch --manifest-path fuzz/Cargo.toml --target "$(rustc -vV | sed -n 's/^host: //p')"
      - name: 'T:run1'
        run: cargo fuzz build html_parse

  coverage:
    name: coverage (${{ matrix.arm }} ${{ matrix.rep }})
    runs-on: ubuntu-24.04
    timeout-minutes: 30
    permissions:
      contents: read
    strategy:
      fail-fast: false
      max-parallel: 2
      matrix:
        rep: [1, 2, 3, 4, 5]
        arm: [warm, cold]
    defaults:
      run:
        shell: nix develop .#coverage --command bash -eo pipefail {0}
    steps:
      - uses: actions/checkout@v7
      - uses: ./.github/actions/nix-shell
        with:
          shell: coverage
          entry: toolchain
          save: 'false'
      - name: 'T:restore'
        if: matrix.arm == 'warm'
        uses: actions/cache/restore@v6
        with:
          path: |
            ~/.cargo/registry/index/
            ~/.cargo/registry/cache/
            target/
          key: ${{ runner.os }}-cargo-mold-cov-${{ hashFiles('flake.nix', 'flake.lock', 'rust-toolchain.toml') }}-${{ hashFiles('**/Cargo.lock') }}
          fail-on-cache-miss: true
      - name: 'T:fetch'
        run: |
          cargo fetch --target "$(rustc -vV | sed -n 's/^host: //p')"
      - name: 'T:run1'
        run: cargo llvm-cov --package engine --all-features --lcov --output-path lcov.info --fail-under-lines 85
      - name: 'T:run2'
        run: cargo llvm-cov --package css --package network --package window --package html --all-features --ignore-filename-regex '(/application/|/infrastructure/)' --lcov --output-path lcov-v0-5.info --fail-under-lines 85
```
