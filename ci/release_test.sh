#!/usr/bin/env bash
# Tests of ci/release.sh against throwaway repositories. `tools release package|notes` run for real when `tools`
# is on PATH (the flake shell); the tag and the GitHub Release are always stubs, so nothing is ever published.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
script="$root/ci/release.sh"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=test GIT_AUTHOR_EMAIL=test@example.invalid
export GIT_COMMITTER_NAME=test GIT_COMMITTER_EMAIL=test@example.invalid
unset GITHUB_OUTPUT GITHUB_ACTIONS
failures=0

# expect <name> <expected status> <text in the output> <command...>
expect() {
    local name=$1 status=$2 text=$3 actual=0 output
    shift 3
    output=$("$@" 2>&1) || actual=$?
    if [[ $actual -eq $status && $output == *"$text"* ]]; then
        return
    fi
    printf 'FAIL %s: status %s (want %s), output:\n%s\n' "$name" "$actual" "$status" "$output" >&2
    failures=$((failures + 1))
}

manifest() {
    printf '[workspace.package]\nversion = "%s"\n\n[dependencies]\nversion = "9.9.9"\n' "$1" >Cargo.toml
}

milestones() {
    printf '    { title = "v0.6.0", state = "closed" },\n    { title = "v0.10.0", state = "%s" },\n' "$1" >tools.toml
}

git init --quiet --bare "$work/origin.git"
git init --quiet --initial-branch=main "$work/repo"
cd "$work/repo"
git remote add origin "$work/origin.git"

# --- check -------------------------------------------------------------------
manifest 0.6.0
milestones open
printf '## [Unreleased]\n\n## [0.6.0] - 2026-01-01\n' >CHANGELOG.md
expect "consistent" 0 "agrees" "$script" check
manifest 0.7.0
expect "version without a section" 1 "no '## [0.7.0]' section" "$script" check
printf '## [0.7.0] - 2026-01-02\n' >>CHANGELOG.md
expect "version ahead of the milestones" 1 "highest closed milestone in tools.toml (v0.6.0)" "$script" check
manifest 0.6.0
milestones closed
expect "milestone closed without a bump" 1 "(v0.10.0)" "$script" check
manifest 0.11.0-rc.1
printf '## [0.11.0-rc.1] - 2026-01-03\n' >>CHANGELOG.md
expect "a candidate closes no milestone" 0 "agrees" "$script" check

# --- decide ------------------------------------------------------------------
commit() {
    manifest "$1"
    git add -A
    git commit --quiet --allow-empty -m "$1"
    git rev-parse HEAD
}
first=$(commit 0.1.0)
bumped=$(commit 0.6.0)
unrelated=$(commit 0.6.0)
git push --quiet origin main

decide() {
    EVENT=$1 BEFORE=$2 AFTER=$3 TAG_INPUT=${4:-} REF_INPUT=${5:-} "$script" decide
}
expect "a bump releases" 0 "commit=$bumped" decide push "$first" "$bumped"
expect "an unchanged version does not" 0 "release=false" decide push "$bumped" "$unrelated"
expect "an unknown before does not" 0 "release=false" decide push 0000000000000000000000000000000000000000 "$bumped"
expect "a bad tag is refused" 1 "is not vX.Y.Z" decide workflow_dispatch "" "$unrelated" 'v1;id'
expect "dispatch of a missing tag takes the run's commit" 0 "commit=$unrelated" \
    decide workflow_dispatch "" "$unrelated" v0.6.0
git tag v0.6.0 "$bumped"
git push --quiet origin v0.6.0
expect "an existing tag is not released by a push" 0 "release=false" decide push "$first" "$bumped"
expect "dispatch of an existing tag takes its commit" 0 "commit=$bumped" \
    decide workflow_dispatch "" "$unrelated" v0.6.0

expect "an unknown ref is refused" 1 "cannot resolve 'nowhere'" \
    decide workflow_dispatch "" "$unrelated" v0.7.0 nowhere
git switch --quiet -c side
outside=$(commit 0.7.0)
git push --quiet origin side
git switch --quiet main
expect "a ref outside main is refused" 1 "not an ancestor of origin/main" \
    decide workflow_dispatch "" "$unrelated" v0.7.0 side
git tag v0.7.0 "$outside"
git push --quiet origin v0.7.0
expect "a tag outside main is refused" 1 "not an ancestor of origin/main" \
    decide workflow_dispatch "" "$unrelated" v0.7.0

# --- publish -----------------------------------------------------------------
if ! command -v tools >/dev/null; then
    echo "release_test: tools not on PATH, publish not tested"
else
    real_tools=$(command -v tools)
    mkdir -p "$work/stubs"
    cat >"$work/stubs/tools" <<STUB
#!/usr/bin/env bash
if [[ \$1 == release && \$2 == tag ]]; then
    echo "tools \$*" >>"$work/calls"
    [[ -z \${REFUSE_TAG:-} ]] && echo "tag=v0.6.0" >>"\$GITHUB_OUTPUT"
    exit 0
fi
exec "$real_tools" "\$@"
STUB
    cat >"$work/stubs/gh" <<STUB
#!/usr/bin/env bash
[[ \$2 != view ]] || exit 1
echo "gh \$*" >>"$work/calls"
STUB
    chmod +x "$work/stubs/tools" "$work/stubs/gh"
    for target in x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu aarch64-apple-darwin x86_64-pc-windows-msvc; do
        mkdir -p "$work/binaries/bin-$target"
        echo "$target" >"$work/binaries/bin-$target/alloy"
        [[ $target != *windows* ]] || mv "$work/binaries/bin-$target/alloy" "$work/binaries/bin-$target/alloy.exe"
    done
    cp "$root/tools.toml" "$root/LICENSE" "$root/README.md" "$root/CHANGELOG.md" .
    release=$(commit 0.6.0)

    publish() {
        PATH="$work/stubs:$PATH" EVENT=push BEFORE="$bumped" TAG=v0.6.0 COMMIT="$release" \
            BINARIES="$work/binaries" GITHUB_REPOSITORY=jaoppb/alloy "$script" publish
    }
    expect "publishes every target" 0 "" publish
    calls=$(<"$work/calls")
    for target in x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu aarch64-apple-darwin x86_64-pc-windows-msvc; do
        for suffix in tar.gz tar.gz.sha256; do
            [[ $calls == *"alloy-v0.6.0-$target.$suffix"* ]] ||
                expect "asset alloy-v0.6.0-$target.$suffix" 0 "missing" true
        done
    done
    expect "tags before releasing" 0 "tools release tag push $bumped $release" sed -n 1p "$work/calls"
    archive=$(grep -o "[^ ]*windows-msvc.tar.gz " "$work/calls" | head -n 1)
    expect "the Windows binary keeps its suffix" 0 "/alloy.exe" tar -tzf "${archive% }"
    : >"$work/calls"
    export REFUSE_TAG=1
    expect "no release without this run's tag" 1 "was not tagged" publish
    expect "no gh call after a refused tag" 1 "" grep -q '^gh ' "$work/calls"
fi

[[ $failures -eq 0 ]] || exit 1
echo "release_test: ok"
