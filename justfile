# Alloy — developer task runner.
#
#   just              list every recipe
#   just gate         run the full local quality gate (mirrors CI)
#   just run --script scripts/hello.rhai
#   just test engine
#
# Thin wrappers over cargo + rumdl. `just` replaces the old Makefile: this is a
# command runner, not a compiler recipe, and `just` says so honestly (no phony
# targets, no implicit file rules). Source of truth stays lefthook.yml,
# package.json and .github/workflows/ci.yml.

set shell := ["bash", "-eu", "-o", "pipefail", "-c"]

cargo := env_var_or_default("CARGO", "cargo")
# cargo-fuzz exports its own RUSTFLAGS, which replaces `target.*.rustflags` in .cargo/config.toml
# and would drop mold on Linux (#153); repeat the flag for it. Empty elsewhere (mold is Linux-only).
fuzz_env := if os() == "linux" { "RUSTFLAGS='-C link-arg=-fuse-ld=mold'" } else { "" }

# Clippy invocation used everywhere (matches lefthook.yml / CI / package.json).
clippy_flags := "--workspace --all-targets --all-features -- -D warnings"
# Coverage gate: line coverage of `engine`, threshold from roadmap §5.
cov_pkg := "engine"
cov_min := "85"

# Show this help (default recipe).
_default:
    @just --list --unsorted

# --- build / run --------------------------------------------------------

# Debug build of the whole workspace
build:
    {{cargo}} build --workspace

# Optimised build of the whole workspace
release:
    {{cargo}} build --workspace --release

# Fast type-check, all targets
check:
    {{cargo}} check --workspace --all-targets

# Run the alloy binary   (just run --help)
run *args:
    {{cargo}} run -p alloy -- {{args}}

# Run the bundled example muscle script through alloy
script:
    {{cargo}} run -p alloy -- --script scripts/hello.rhai

# --- tests ------------------------------------------------------------

# Run tests   (just test engine "-- name"  →  scoped;  just test  →  workspace)
test crate="" *args="":
    {{cargo}} test {{ if crate == "" { "--workspace" } else { "-p " + crate } }} {{args}}

# Run the RuntimeEngine port conformance suites (Mock + Rhai)
conformance:
    {{cargo}} test -p engine -p rhai-runtime

# --- formatting / lint ---------------------------------------------

# Auto-format Rust + Markdown
fmt:
    {{cargo}} fmt --all
    rumdl fmt .

# Verify formatting without writing (Rust + Markdown)
fmt-check:
    {{cargo}} fmt --all --check
    rumdl fmt --check .

# Clippy (warnings = errors) + rumdl
lint:
    {{cargo}} clippy {{clippy_flags}}
    rumdl check .

# Apply clippy + rustfmt autofixes to the working tree
fix:
    {{cargo}} clippy --workspace --all-targets --all-features --fix --allow-dirty --allow-staged
    {{cargo}} fmt --all

# --- quality gates -------------------------------------------------

# Full local gate (CI minus the 3-OS matrix, cargo-fuzz's 10min/target runs, and benches)
gate: fmt-check lint check test deny coverage arch layering css-conformance unsafe-audit release-check
    @echo "✓ all local gates passed"

# Alias for `gate`
ci: gate

# Version, CHANGELOG.md and closed milestones agree; release script and third-party notices tests (#324)
release-check:
    ./ci/release.sh check
    ./ci/release_test.sh

# unsafe-by-threat-surface audit (ADR-0018). Blocking since v0.5 Phase P —
# see ci/unsafe_audit.sh for the forbid-only sweep + direct-dependency scan.
unsafe-audit:
    ./ci/unsafe_audit.sh

# Hook-dispatch overhead vs. the committed baseline (PRD-001 N-01, <10us).
hook-benchmark:
    ./ci/hook_benchmark.sh

# ADR-0018 row-1 decoders under cargo-fuzz, 10 min/target (requires nightly
# and cargo-fuzz — not part of `just gate`, CI-only otherwise).
fuzz target="":
    @command -v cargo-fuzz >/dev/null || { echo "cargo-fuzz not found — run: nix develop .#fuzz"; exit 1; }
    @for t in {{ if target == "" { "inflate png_decode css_parse html_parse layout history_file" } else { target } }}; do \
        corpus=""; options=""; \
        if [ "$t" = layout ]; then \
            mkdir -p fuzz/corpus/layout; corpus="fuzz/corpus/layout fuzz/seeds/layout"; \
            options="-dict=fuzz/dictionaries/layout.dict -len_control=0 -max_len=4096"; \
        fi; \
        if [ "$t" = history_file ]; then \
            mkdir -p fuzz/corpus/history_file; corpus="fuzz/corpus/history_file fuzz/seeds/history_file"; \
            options="-dict=fuzz/dictionaries/history_file.dict"; \
        fi; \
        {{ fuzz_env }} cargo fuzz run $t $corpus -- -max_total_time=600 $options || exit 1; \
    done

# Prove the artifacts under a directory (default target/debug/deps) were linked by mold (#153).
verify-mold *dirs:
    ./ci/verify_mold.sh {{dirs}}

# Supply-chain audit: licenses, advisories, bans, sources
deny:
    @command -v cargo-deny >/dev/null || { echo "cargo-deny not found — run: nix develop"; exit 1; }
    {{cargo}} deny check -D license-exception-not-encountered

# Just the security-advisory half of `deny` (fast)
audit:
    @command -v cargo-deny >/dev/null || { echo "cargo-deny not found — run: nix develop"; exit 1; }
    {{cargo}} deny check advisories

# Line coverage of the engine crate, and of css/network/window/html's domain/
# (v0.5 Phase P); both fail under the roadmap threshold.
coverage:
    @command -v cargo-llvm-cov >/dev/null || { echo "cargo-llvm-cov not found — run: nix develop"; exit 1; }
    {{cargo}} llvm-cov --package {{cov_pkg}} --all-features --summary-only --fail-under-lines {{cov_min}}
    {{cargo}} llvm-cov --package css --package network --package window --package html --all-features \
        --ignore-filename-regex '(/application/|/infrastructure/)' \
        --summary-only --fail-under-lines {{cov_min}}

# Write an HTML coverage report under target/llvm-cov/html
coverage-html:
    @command -v cargo-llvm-cov >/dev/null || { echo "cargo-llvm-cov not found — run: nix develop"; exit 1; }
    {{cargo}} llvm-cov --package {{cov_pkg}} --all-features --html
    @echo "report: target/llvm-cov/html/index.html"

# CSS + HTML support manifests: MANIFEST.md, the registries and the parser
# must agree in every direction (relatório §2.8:350-354). No bless path by design.
css-conformance:
    {{cargo}} test -p css --test manifest_runner
    {{cargo}} test -p html --test manifest_runner

# Architecture gate: layers, dependencies, `tracing` + no-`unwrap` (arch-lint)
arch:
    @command -v arch-lint >/dev/null || { echo "arch-lint not found — run: nix develop"; exit 1; }
    arch-lint check

# Prove core/engine links no script interpreter (ADR-0002 / ADR-0011 item 2) and
# that the no-window build links no winit/softbuffer.
# Renamed from `no-engine` in v0.5 Phase P (kept as an alias below) — it now
# covers every subsystem's layering rule, not only the engine's. The per-crate
# import boundaries (css/network/window/rhai-runtime) live in arch-lint.toml — `just arch`.
layering:
    @{{cargo}} tree -p engine --edges normal --prefix none
    @if {{cargo}} tree -p engine --edges normal --prefix none \
        | grep -Eiq '^(rhai|boa_engine|rquickjs|deno_core|v8|mlua|rlua) '; then \
        echo "✗ core/engine linked a script interpreter"; exit 1; \
    else \
        echo "✓ core/engine is interpreter-free"; \
    fi
    @if {{cargo}} tree -p window --no-default-features --edges normal --prefix none | grep -Eiq '^(winit|softbuffer) '; then \
        echo "✗ core/window --no-default-features still links winit/softbuffer"; exit 1; \
    else \
        echo "✓ core/window --no-default-features (no-window) links neither winit nor softbuffer"; \
    fi
    @if {{cargo}} tree -p clipboard --no-default-features --edges normal --prefix none | grep -Eiq '^(arboard|smithay-clipboard|wayland-clipboard) '; then \
        echo "✗ core/clipboard --no-default-features still links a system clipboard"; exit 1; \
    else \
        echo "✓ core/clipboard --no-default-features (no-clipboard) links no system clipboard"; \
    fi

# Alias for `layering` (pre-v0.5-Phase-P name).
no-engine: layering

# --- web-tests server -------------------------------------------------

# Start Caddy local test server via Docker Compose
serve-tests:
    docker compose -f web-tests/docker-compose.yml up -d
    @echo "✓ Caddy web test server running at http://localhost:8080"

# Stop Caddy local test server
stop-tests:
    docker compose -f web-tests/docker-compose.yml down
    @echo "✓ Caddy web test server stopped"

# Run smoke test verifying Caddy endpoints and alloy rendering
test-web:
    ./scripts/smoke_web_tests.sh

# --- repository declaration (tools.toml, issue #334) ----------------------
# Not in `just gate`: they need gh authentication and the network. CI runs them in
# .github/workflows/tools.yml; `nix develop .#repo` is the light shell for them.

# Check that tools.toml parses and needs no schema migration
[group('repo')]
config-check:
    @command -v tools >/dev/null || { echo "tools not found — run: nix develop"; exit 1; }
    tools config check

# Audit the GitHub issues against tools.toml: type, area, milestone, parent and pending label migrations (needs gh authentication)
[group('repo')]
issues-check *args:
    @command -v tools >/dev/null || { echo "tools not found — run: nix develop"; exit 1; }
    tools issues check {{args}}

# Check that GitHub labels, milestones, merge settings and rulesets match tools.toml (the settings need gh authentication with push access)
[group('repo')]
repo-check *args:
    @command -v tools >/dev/null || { echo "tools not found — run: nix develop"; exit 1; }
    tools repo check {{args}}

# Check that the GitHub labels match tools.toml (read-only; the CI job uses it because a read-only token cannot read the merge settings)
[group('repo')]
repo-labels-check *args:
    @command -v tools >/dev/null || { echo "tools not found — run: nix develop"; exit 1; }
    tools repo labels check {{args}}

# Check that the GitHub milestones match tools.toml (read-only)
[group('repo')]
repo-milestones-check *args:
    @command -v tools >/dev/null || { echo "tools not found — run: nix develop"; exit 1; }
    tools repo milestones check {{args}}

# Apply tools.toml to GitHub. Manual only: it refuses to delete a label issues or PRs still carry (exit 1); see the migration order in tools.toml
[group('repo')]
repo-sync *args:
    @command -v tools >/dev/null || { echo "tools not found — run: nix develop"; exit 1; }
    tools repo sync {{args}}

# Print the Status moves the workflow plans for the GitHub Project and write nothing; exits 1 on planned moves or frozen cards (needs gh authentication with the `project` scope)
[group('repo')]
project-cards-check *args:
    @command -v tools >/dev/null || { echo "tools not found — run: nix develop"; exit 1; }
    tools project cards check {{args}}

# Move the Project cards to the Status the workflow derives. Manual only: it writes to the Project, so no CI job runs it (issue #335)
[group('repo')]
project-cards-sync *args:
    @command -v tools >/dev/null || { echo "tools not found — run: nix develop"; exit 1; }
    tools project cards sync {{args}}

# File the version bump issue of a release (major|minor|patch|X.Y.Z); needs gh authentication
[group('repo')]
release-issue *args:
    @command -v tools >/dev/null || { echo "tools not found — run: nix develop"; exit 1; }
    tools release issue {{args}}

# Open the pull request that bumps the version (`<target> --issue N`); merging it publishes the release
[group('repo')]
release-bump *args:
    @command -v tools >/dev/null || { echo "tools not found — run: nix develop"; exit 1; }
    tools release bump {{args}}

# --- misc -------------------------------------------------------------

# Dependency tree for the whole workspace
tree:
    {{cargo}} tree

# Build API docs and open them
doc:
    {{cargo}} doc --workspace --no-deps --open

# Refresh Cargo.lock (it is versioned — commit the change deliberately)
update:
    {{cargo}} update

# Check the flake shell (Linux and Apple Silicon macOS, ADR-0029) and install the git hooks
setup:
    @case "$(uname -s)" in Linux|Darwin) [ -n "${ALLOY_DEV_SHELL:-}" ] || { echo "not in the flake shell — run: nix develop (or direnv allow)"; exit 1; };; esac
    lefthook install

# (Re)install the lefthook git hooks
hooks:
    lefthook install

# Remove cargo build artifacts
clean:
    {{cargo}} clean

