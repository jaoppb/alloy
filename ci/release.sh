#!/usr/bin/env bash
# The release process's own checks and steps (#324, ADR-0030). `tools release` (tools.toml) does the version
# arithmetic, the tag and the archives; this script holds what it does not: the consistency check, the decision
# to release, and publishing the archives of several targets.
#
#   ci/release.sh check     the workspace version has a changelog section and matches the closed milestones
#   ci/release.sh decide    CI: whether this run releases, and which commit (writes release, tag, commit)
#   ci/release.sh publish   CI: archive the built binaries, tag and publish the GitHub Release
#   ci/release.sh source <commit> <out-dir>
#                           download the LGPL source a release of that commit attaches (ADR-0038)
set -euo pipefail

script=$(realpath "$0")
TAG_PATTERN='^v[0-9]+\.[0-9]+\.[0-9]+(-rc\.[1-9][0-9]*)?$'
TARGETS=(x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu aarch64-apple-darwin x86_64-pc-windows-msvc)
# Its blur protocol is LGPL and compiled into the Linux binaries, so each release offers its source (ADR-0038).
LGPL_CRATE=wayland-protocols-plasma

die() {
    echo "release: $*" >&2
    exit 1
}

# The `[workspace.package]` version of the Cargo.toml on stdin.
workspace_version() {
    awk '
        /^\[/ { in_package = ($0 == "[workspace.package]") }
        in_package && /^version *=/ { split($0, parts, "\""); print parts[2]; exit }
    '
}

# The highest `vX.Y.Z` milestone tools.toml declares closed, without the `v`.
closed_milestone() {
    sed -nE 's/^ *\{ *title = "v([0-9]+\.[0-9]+\.[0-9]+)".*state = "closed".*/\1/p' tools.toml | sort -V | tail -n 1
}

check() {
    local version closed
    version=$(workspace_version <Cargo.toml)
    [[ -n $version ]] || die "Cargo.toml has no [workspace.package] version"
    grep -qE "^## \[${version//./\\.}\]( |$)" CHANGELOG.md ||
        die "CHANGELOG.md has no '## [$version]' section for the workspace version"
    # A release candidate closes no milestone.
    if [[ $version != *-rc.* ]]; then
        closed=$(closed_milestone)
        [[ $version == "$closed" ]] ||
            die "workspace version $version differs from the highest closed milestone in tools.toml (v${closed:-none})"
    fi
    echo "release: version $version agrees with CHANGELOG.md and tools.toml"
}

output() {
    echo "$1=$2" >>"${GITHUB_OUTPUT:-/dev/stdout}"
}

tag_exists() {
    local status=0
    git ls-remote --exit-code origin "refs/tags/$1" >/dev/null || status=$?
    [[ $status -eq 0 || $status -eq 2 ]] || die "cannot query the tags on origin"
    [[ $status -eq 0 ]]
}

resolve_commit() {
    git rev-parse --verify --quiet --end-of-options "$1^{commit}" ||
        git rev-parse --verify --quiet --end-of-options "origin/$1^{commit}" ||
        die "cannot resolve '$1' to a commit"
}

skip() {
    echo "::notice::$*"
    output release false
}

# The build runs the commit's code on the default branch and publishes it, so only history of main may be
# released, whatever ref or tag a run by hand names.
release_commit() {
    git merge-base --is-ancestor "$2" origin/main || die "$2 is not an ancestor of origin/main: refusing to release it"
    output release true
    output tag "$1"
    output commit "$2"
}

# A push releases only when it changed the version and the tag is missing, so a later unrelated Cargo.toml
# change never releases under a version an earlier commit bumped.
decide_push() {
    local before after tag
    git cat-file -e "${BEFORE:?}^{commit}" 2>/dev/null ||
        { skip "cannot compare with the commit before this push; to release, run this workflow by hand"; return; }
    before=$(git show "$BEFORE:Cargo.toml" | workspace_version)
    after=$(git show "${AFTER:?}:Cargo.toml" | workspace_version)
    [[ $before != "$after" ]] || { skip "this push did not change the version $after"; return; }
    tag="v$after"
    [[ $tag =~ $TAG_PATTERN ]] || { skip "'$after' is not a release version"; return; }
    if tag_exists "$tag"; then
        skip "tag $tag already exists"
        return
    fi
    release_commit "$tag" "$AFTER"
}

# The manual recovery: an existing tag is released as it is, a missing one at TAG_REF (else this run's commit).
decide_dispatch() {
    local tag=${TAG_INPUT:?} ref=${REF_INPUT:-} commit
    [[ $tag =~ $TAG_PATTERN ]] || die "'$tag' is not vX.Y.Z or vX.Y.Z-rc.N"
    if [[ -z $ref ]]; then
        ref=${AFTER:?}
        ! tag_exists "$tag" || ref="refs/tags/$tag"
    fi
    # On its own line: a failure inside an argument's substitution would not stop the script.
    commit=$(resolve_commit "$ref")
    release_commit "$tag" "$commit"
}

decide() {
    case ${EVENT:?} in
        push) decide_push ;;
        workflow_dispatch) decide_dispatch ;;
        *) die "unknown event '$EVENT'" ;;
    esac
}

# Archives every target into $2 from the binaries in $3/bin-<target>/, with the files of the release commit
# checked out at $4, and that target's third-party notices.
package() {
    local tag=$1 out=$2 binaries=$3 tree=$4 target binary config
    for target in "${TARGETS[@]}"; do
        binary=alloy
        config="$tree/tools.toml"
        if [[ $target == *-windows-* ]]; then
            # `[release.package]` names one file per binary; Windows adds the suffix.
            binary=alloy.exe
            config="$tree/tools.windows.toml"
            sed 's#release/alloy"#release/alloy.exe"#' "$tree/tools.toml" >"$config"
        fi
        mkdir -p "$tree/target/$target/release"
        install -m 755 "$binaries/bin-$target/$binary" "$tree/target/$target/release/$binary"
        # Fails here, before any tag, on a crate without a known licence text.
        "$(dirname "$script")/third_party_notices.sh" "$tag" "$target" "$tree" "$tree"
        tools --config "$config" release package "$tag" "$target" "$out"
    done
}

# "<version> <checksum>" of each version of the crate $1 in the Cargo.lock on stdin.
locked_crate() {
    awk -v crate="$1" '
        function emit() { if (name == crate) print version, checksum; name = version = checksum = "" }
        /^\[/ { emit() }
        /^(name|version|checksum) = / {
            split($0, parts, "\"")
            if ($1 == "name") name = parts[2]
            if ($1 == "version") version = parts[2]
            if ($1 == "checksum") checksum = parts[2]
        }
        END { emit() }
    '
}

# Downloads into $2, each with its `.sha256`, the .crate files of the LGPL crate that the Cargo.lock $1 locks, and
# fails unless each one is exactly what that file locked. A lockfile without the crate has nothing to attach.
lgpl_source() {
    local lock=$1 out=$2 locked version checksum file
    [[ -s $lock ]] || die "no Cargo.lock to take the version of $LGPL_CRATE from"
    locked=$(locked_crate "$LGPL_CRATE" <"$lock")
    [[ -n $locked ]] || return 0
    mkdir -p "$out"
    while read -r version checksum; do
        [[ -n $checksum ]] || die "Cargo.lock holds no checksum for $LGPL_CRATE $version"
        file="$LGPL_CRATE-$version.crate"
        curl --fail --silent --show-error --location --retry 3 --output "$out/$file" \
            "https://static.crates.io/crates/$LGPL_CRATE/$file" || die "cannot download $file"
        (cd "$out" && sha256sum "$file" >"$file.sha256")
        [[ $(cut -d ' ' -f 1 "$out/$file.sha256") == "$checksum" ]] ||
            die "$file does not have the checksum in Cargo.lock"
    done <<<"$locked"
}

source_of() {
    local commit out=$2 work
    commit=$(resolve_commit "$1")
    work=$(mktemp -d)
    git show "$commit:Cargo.lock" >"$work/Cargo.lock"
    lgpl_source "$work/Cargo.lock" "$out"
    rm -rf "$work"
}

# Creates the tag through `tools release tag`, which refuses to move one.
create_tag() {
    local tag=$1 commit=$2 outputs
    outputs=$(mktemp)
    case ${EVENT:?} in
        push) GITHUB_OUTPUT=$outputs tools release tag push "${BEFORE:?}" "$commit" ;;
        workflow_dispatch) GITHUB_OUTPUT=$outputs tools release tag dispatch "$tag" "$commit" ;;
        *) die "unknown event '$EVENT'" ;;
    esac
    grep -qx "tag=$tag" "$outputs" ||
        die "$tag was not tagged by this run; if it already exists, run this workflow by hand with that tag"
}

publish() {
    local tag=${TAG:?} commit=${COMMIT:?} work flags=()
    work=$(mktemp -d)
    git worktree add --quiet --detach "$work/tree" "$commit"
    # Everything that can fail runs before the tag exists.
    package "$tag" "$work/dist" "${BINARIES:?}" "$work/tree"
    lgpl_source "$work/tree/Cargo.lock" "$work/dist"
    tools release notes "$tag" --changelog "$work/tree/CHANGELOG.md" --output "$work/notes.md"
    create_tag "$tag" "$commit"
    [[ $tag != *-rc.* ]] || flags=(--prerelease)
    if gh release view "$tag" >/dev/null 2>&1; then
        gh release upload "$tag" "$work"/dist/* --clobber
        return
    fi
    gh release create "$tag" "$work"/dist/* --verify-tag --title "$tag" --notes-file "$work/notes.md" "${flags[@]}"
}

case ${1:-} in
    check) check ;;
    decide) decide ;;
    publish) publish ;;
    source)
        [[ $# -eq 3 ]] || die "usage: ci/release.sh source <commit> <out-dir>"
        source_of "$2" "$3"
        ;;
    *) die "usage: ci/release.sh check|decide|publish|source" ;;
esac
