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

# --- third-party notices -----------------------------------------------------
notices="$root/ci/third_party_notices.sh"
# The real workspace, so a dependency without a usable licence text fails on the pull request that adds it.
for target in x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu aarch64-apple-darwin x86_64-pc-windows-msvc; do
    expect "notices of $target" 0 "crates for $target" "$notices" v0.6.0 "$target" "$work/notices/$target" "$root"
done
# KDE's LGPL blur protocol is compiled into the Linux binaries only (ADR-0038).
linux="$work/notices/x86_64-unknown-linux-gnu/THIRD-PARTY-NOTICES.txt"
expect "states the LGPL library" 0 "covered by the GNU Lesser General Public License" cat "$linux"
expect "says where its source is" 0 "crates/wayland-protocols-plasma/" cat "$linux"
locked_version=$(grep -A1 '^name = "wayland-protocols-plasma"$' "$root/Cargo.lock" | sed -n 's/^version = "\(.*\)"/\1/p')
expect "names the file attached to the release" 0 \
    "attached to this release, as wayland-protocols-plasma-$locked_version.crate" cat "$linux"
expect "says which release" 0 "https://github.com/jaoppb/alloy/releases/tag/v0.6.0" cat "$linux"
expect "holds the LGPL text" 0 "GNU LESSER GENERAL PUBLIC LICENSE" cat "$linux"
expect "no LGPL statement without the library" 1 "" \
    grep -q "covered by the GNU Lesser" "$work/notices/aarch64-apple-darwin/THIRD-PARTY-NOTICES.txt"

# The failures, over a one-dependency tree and a stub cargo.
mkdir -p "$work/cargo" "$work/fixture/ci/licenses" "$work/dependency"
cat >"$work/cargo/cargo" <<STUB
#!/usr/bin/env bash
if [[ \$1 == tree ]]; then
    cat "$work/packages"
else
    cat "$work/metadata.json"
fi
STUB
chmod +x "$work/cargo/cargo"
touch "$work/fixture/ci/licenses/whatwg.txt"
text="Permission is hereby granted, free of charge, to any person"

# fixture <licence> [<source>]
fixture() {
    jq -n --arg licence "$1" --arg manifest "$work/dependency/Cargo.toml" \
        --arg source "${2:-registry+https://github.com/rust-lang/crates.io-index}" \
        '{packages: [{name: "dependency", version: "1.0.0", license: $licence, manifest_path: $manifest,
            source: $source, authors: []}]}' >"$work/metadata.json"
    : >"$work/fixture/ci/licenses/overrides.txt"
    echo "dependency v1.0.0" >"$work/packages"
    rm -f "$work/dependency"/LICENSE*
}

generate() {
    PATH="$work/cargo:$PATH" "$notices" v0.6.0 x86_64-unknown-linux-gnu "$work/out" "$work/fixture"
}

fixture "Apache-2.0 OR MIT"
echo "$text" >"$work/dependency/LICENSE-MIT"
expect "a licence with its text" 0 "1 crates" generate
expect "states the licence relied on" 0 "used under: MIT" cat "$work/out/THIRD-PARTY-NOTICES.txt"
expect "says where the source is" 0 "tree/v0.6.0" cat "$work/out/THIRD-PARTY-NOTICES.txt"
fixture "MIT AND ISC"
echo "$text" >"$work/dependency/LICENSE"
expect "every part of a conjunction needs a text" 1 "no known licence text satisfies" generate
fixture "(MIT OR ISC) AND Apache-2.0"
echo "$text" >"$work/dependency/LICENSE"
echo "terms and conditions for use, reproduction, and distribution" >"$work/dependency/LICENSE-APACHE"
expect "alternatives inside a conjunction" 0 "1 crates" generate
fixture "MIT OR ISC AND Apache-2.0"
echo "$text" >"$work/dependency/LICENSE"
expect "an expression it cannot read" 1 "no known licence text satisfies" generate
fixture "LicenseRef-proprietary"
echo "$text" >"$work/dependency/LICENSE"
expect "an unknown licence" 1 "no known licence text satisfies" generate
fixture ""
expect "no declared licence" 1 "declares no SPDX licence" generate
fixture "MIT"
expect "no licence text" 1 "ships no licence text" generate
echo "$text" >"$work/fixture/ci/licenses/dependency-MIT.txt"
echo "dependency dependency-MIT.txt" >"$work/fixture/ci/licenses/overrides.txt"
expect "a committed text fills the gap" 0 "1 crates" generate
expect "a committed text is listed without this machine's path" 0 \
    "dependency 1.0.0: ci/licenses/dependency-MIT.txt" cat "$work/out/THIRD-PARTY-NOTICES.txt"
expect "nor anywhere else" 1 "" grep -qF "$work" "$work/out/THIRD-PARTY-NOTICES.txt"
echo "$text" >"$work/dependency/LICENSE"
expect "a committed text the crate made redundant" 1 "remove its line" generate
# Two versions of one crate, and only the second ships its text.
fixture MIT
mkdir -p "$work/dependency-2"
echo "$text" >"$work/dependency-2/LICENSE"
jq --arg manifest "$work/dependency-2/Cargo.toml" \
    '.packages += [.packages[0] + {version: "2.0.0", manifest_path: $manifest}]' \
    "$work/metadata.json" >"$work/both.json"
mv "$work/both.json" "$work/metadata.json"
printf 'dependency v1.0.0\ndependency v2.0.0\n' >"$work/packages"
echo "dependency dependency-MIT.txt" >"$work/fixture/ci/licenses/overrides.txt"
expect "a line for the crate reaches a version that ships its text" 1 "dependency@<version>" generate
echo "dependency@1.0.0 dependency-MIT.txt" >"$work/fixture/ci/licenses/overrides.txt"
expect "a line for one version leaves the other its own text" 0 "2 crates" generate
fixture "MIT" "git+https://example.invalid/dependency"
expect "a source other than crates.io" 1 "does not come from crates.io" generate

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
    # Stands for the download: the file is named after the address it was asked from.
    cat >"$work/stubs/curl" <<STUB
#!/usr/bin/env bash
[[ -z \${REFUSE_DOWNLOAD:-} ]] || exit 22
while [[ \$1 != --output ]]; do shift; done
echo "\${3##*/}" >"\$2"
STUB
    chmod +x "$work/stubs/tools" "$work/stubs/gh" "$work/stubs/curl"
    for target in x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu aarch64-apple-darwin x86_64-pc-windows-msvc; do
        mkdir -p "$work/binaries/bin-$target"
        echo "$target" >"$work/binaries/bin-$target/alloy"
        [[ $target != *windows* ]] || mv "$work/binaries/bin-$target/alloy" "$work/binaries/bin-$target/alloy.exe"
    done
    cp "$root/tools.toml" "$root/LICENSE" "$root/README.md" "$root/CHANGELOG.md" .
    fixture MIT
    echo "$text" >"$work/dependency/LICENSE"
    cp -r "$work/fixture/ci" .
    cp "$work/cargo/cargo" "$work/stubs/cargo"
    # lockfile <version> [<checksum>]
    lockfile() {
        printf '[[package]]\nname = "wayland-protocols-plasma"\nversion = "%s"\n' "$1" >Cargo.lock
        [[ -z ${2:-} ]] || printf 'checksum = "%s"\n' "$2" >>Cargo.lock
        printf '\n[[package]]\nname = "other"\nversion = "9.9.9"\nchecksum = "0"\n' >>Cargo.lock
    }
    # What `sha256sum` answers for the stubbed download of version $1.
    checksum_of() {
        echo "wayland-protocols-plasma-$1.crate" | sha256sum | cut -d ' ' -f 1
    }
    lockfile 1.2.3 "$(checksum_of 1.2.3)"
    release=$(commit 0.6.0)
    # The release commit's lockfile counts, not the one of the checkout.
    lockfile 7.7.7 "$(checksum_of 7.7.7)"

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
    source_file=wayland-protocols-plasma-1.2.3.crate
    for asset in "$source_file" "$source_file.sha256"; do
        [[ $calls == *"/dist/$asset "* ]] || expect "asset $asset" 0 "missing" true
    done
    checksum_file=$(grep -o "[^ ]*$source_file.sha256" "$work/calls")
    # shellcheck disable=SC2016 # expanded by the inner shell
    expect "the source checksum verifies" 0 "$source_file: OK" \
        sh -c 'cd "$(dirname "$1")" && sha256sum --check "$(basename "$1")"' sh "$checksum_file"
    archive=$(grep -o "[^ ]*windows-msvc.tar.gz " "$work/calls" | head -n 1)
    expect "the Windows binary keeps its suffix" 0 "/alloy.exe" tar -tzf "${archive% }"
    for file in THIRD-PARTY-NOTICES.txt RUST-STD-COPYRIGHT.html; do
        expect "the archive holds $file" 0 "/$file" tar -tzf "${archive% }"
    done
    : >"$work/calls"
    fixture MIT
    expect "a missing licence text fails the release" 1 "ships no licence text" publish
    expect "before anything is tagged" 1 "" grep -q . "$work/calls"
    echo "$text" >"$work/dependency/LICENSE"
    : >"$work/calls"
    export REFUSE_DOWNLOAD=1
    expect "a source that cannot be downloaded fails the release" 1 "cannot download $source_file" publish
    expect "before anything is tagged or released" 1 "" grep -q . "$work/calls"
    unset REFUSE_DOWNLOAD
    # release_of <lockfile arguments...>: commits that lockfile as the release.
    release_of() {
        lockfile "$@"
        release=$(commit 0.6.0)
        : >"$work/calls"
    }
    release_of 1.2.3 "$(checksum_of 4.5.6)"
    expect "another content than the locked one fails the release" 1 "does not have the checksum" publish
    expect "nothing tagged with a wrong checksum" 1 "" grep -q . "$work/calls"
    release_of 1.2.3
    expect "a lockfile without a checksum fails the release" 1 "holds no checksum" publish
    expect "nothing tagged without a checksum" 1 "" grep -q . "$work/calls"
    printf '[[package]]\nname = "other"\nversion = "9.9.9"\n' >Cargo.lock
    release=$(commit 0.6.0)
    expect "a release without the LGPL crate publishes" 0 "" publish
    expect "and attaches no source" 1 "" grep -q '\.crate' "$work/calls"

    # The same download on its own, for a release published before it was attached (v0.6.0).
    release_of 1.2.3 "$(checksum_of 1.2.3)"
    lockfile 7.7.7 "$(checksum_of 7.7.7)"
    expect "source of a commit" 0 "" env PATH="$work/stubs:$PATH" "$script" source "$release" "$work/source"
    # shellcheck disable=SC2016 # expanded by the inner shell
    expect "holds that commit's version and its checksum" 0 "$source_file $source_file.sha256" \
        sh -c 'cd "$1" && echo *' sh "$work/source"
    : >"$work/calls"
    export REFUSE_TAG=1
    expect "no release without this run's tag" 1 "was not tagged" publish
    expect "no gh call after a refused tag" 1 "" grep -q '^gh ' "$work/calls"
fi

[[ $failures -eq 0 ]] || exit 1
echo "release_test: ok"
