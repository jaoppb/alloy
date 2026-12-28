#!/usr/bin/env bash
# The notices that go with a released binary (#324, ADR-0030): the licence texts and copyright notices of the
# third-party code built into one target's `alloy`, written from that commit's Cargo.lock at release time.
#
#   ci/third_party_notices.sh <tag> <target> <out-dir> [<tree>]
#
# writes THIRD-PARTY-NOTICES.txt and RUST-STD-COPYRIGHT.html. It fails, and so fails the release before its tag
# exists, on a crate whose licence it does not know or whose text it cannot find.
set -euo pipefail
shopt -s extglob
export LC_ALL=C

# The licence Alloy relies on when a crate offers several: the first of these whose text the crate ships.
PREFERENCE=(MIT Apache-2.0 ISC BSD-2-Clause BSD-3-Clause Zlib Unicode-3.0 CDLA-Permissive-2.0 CC0-1.0 BSL-1.0 MPL-2.0)

die() {
    echo "third_party_notices: $*" >&2
    exit 1
}

# A phrase only the full text of the licence holds.
phrase() {
    case $1 in
        MIT) echo "permission is hereby granted, free of charge" ;;
        Apache-2.0) echo "terms and conditions for use, reproduction, and distribution" ;;
        ISC) echo "permission to use, copy, modify, and/or distribute" ;;
        BSD-2-Clause | BSD-3-Clause) echo "redistribution and use in source and binary forms" ;;
        Zlib) echo "this software is provided 'as-is'" ;;
        Unicode-3.0) echo "unicode license v3" ;;
        CDLA-Permissive-2.0) echo "community data license agreement" ;;
        CC0-1.0) echo "cc0 1.0 universal" ;;
        BSL-1.0) echo "boost software license - version 1.0" ;;
        MPL-2.0) echo "mozilla public license" ;;
        *) return 1 ;;
    esac
}

# The licences relied on for the SPDX expression $1, given the crate's texts in $2..: one for every `AND`
# term, taken from its `OR` alternatives. Fails on an expression or a text it cannot account for.
chosen_licences() {
    local expression=${1//\// OR } text outside term candidate alternative found chosen=""
    shift
    text=$(cat "$@" | tr -s '[:space:]' ' ' | tr '[:upper:]' '[:lower:]')
    # Only a conjunction of (parenthesised) alternatives is understood.
    [[ ! $expression =~ \([^\)]*\ AND\  ]] || return 1
    if [[ $expression == *" AND "* ]]; then
        outside=${expression//\(*([^)])\)/}
        [[ $outside != *" OR "* ]] || return 1
    fi
    while IFS= read -r term; do
        term=${term//[()]/}
        found=""
        for candidate in "${PREFERENCE[@]}"; do
            while IFS= read -r alternative; do
                [[ ${alternative%+} == "$candidate" && $text == *"$(phrase "$candidate")"* ]] && found=$candidate
            done <<<"${term// OR /$'\n'}"
            [[ -z $found ]] || break
        done
        [[ -n $found ]] || return 1
        chosen+="${chosen:+ AND }$found"
    done <<<"${expression// AND /$'\n'}"
    echo "$chosen"
}

# The licence, copyright and notice files anywhere in a crate, so vendored code keeps its own.
licence_files() {
    find "$1" -type f ! -name '*.rs' \
        \( -iname 'licen[cs]e*' -o -iname 'copying*' -o -iname 'copyright*' -o -iname 'notice*' -o -iname 'unlicense*' \) |
        sort
}

rule() {
    printf '\n%s\n%s\n%s\n\n' "$(printf '=%.0s' {1..100})" "$1" "$(printf -- '-%.0s' {1..100})"
}

[[ $# -ge 3 ]] || die "usage: ci/third_party_notices.sh <tag> <target> <out-dir> [<tree>]"
tag=$1 target=$2 tree=$(cd "${4:-.}" && pwd)
mkdir -p "$3"
out=$(cd "$3" && pwd)
data="$tree/ci/licenses"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/texts"
: >"$work/crates"
: >"$work/xml"
: >"$work/lgpl"

cd "$tree"
cargo metadata --locked --format-version 1 >"$work/metadata.json"
# What `cargo build -p alloy --target` compiles, procedural macros included: their output is in the binary.
cargo tree --locked -p alloy --target "$target" --edges normal --prefix none --format '{p}' >"$work/tree"
awk '{ sub(/^v/, "", $2); print $1 " " $2 }' "$work/tree" | sort -u >"$work/packages"

declare -A override
while read -r name file; do
    [[ -z $name || $name == \#* ]] || override[$name]=$file
done <"$data/overrides.txt"

# name, version, licence, manifest, source and authors of every package of the lockfile.
jq -r '.packages[] | [.name, .version, .license // "", .manifest_path, .source // "", (.authors | join(", "))]
    | join("\u001f")' "$work/metadata.json" >"$work/all"
declare -A record
while IFS= read -r line; do
    IFS=$'\x1f' read -r name version _ <<<"$line"
    record["$name $version"]=$line
done <"$work/all"

count=0
while read -r name version; do
    line=${record["$name $version"]:-}
    [[ -n $line ]] || die "$name $version is not in cargo metadata"
    IFS=$'\x1f' read -r _ _ licence manifest source authors <<<"$line"
    # Path packages are the workspace itself, covered by LICENSE.
    if [[ -z $source ]]; then
        [[ $manifest == "$tree"/* ]] || die "$name $version is a path dependency outside the repository"
        continue
    fi
    [[ $source == registry+*crates.io-index ]] || die "$name $version does not come from crates.io: $source"
    [[ -n $licence ]] || die "$name $version declares no SPDX licence"
    crate=$(dirname "$manifest")
    mapfile -t files < <(licence_files "$crate")
    # A line naming one version wins over a line naming the crate.
    committed=${override[$name@$version]:-${override[$name]:-}}
    if [[ -n $committed ]]; then
        [[ ${#files[@]} -eq 0 ]] ||
            die "$name $version ships a licence text: in overrides.txt, remove its line or name only the versions" \
                "that ship none, as $name@<version>"
        files=("$data/$committed")
    fi
    [[ ${#files[@]} -gt 0 ]] || die "$name $version ($licence) ships no licence text: add it to ci/licenses"
    used=$(chosen_licences "$licence" "${files[@]}") ||
        die "$name $version: no known licence text satisfies '$licence'"
    {
        echo "$name $version"
        echo "    licence: $licence; used under: $used"
        [[ -z $authors ]] || echo "    authors: $authors"
        echo "    source: https://crates.io/api/v1/crates/$name/$version/download"
    } >>"$work/crates"
    count=$((count + 1))
    # One entry for each distinct text, listing the files it came from.
    for file in "${files[@]}"; do
        tr -d '\r' <"$file" >"$work/text"
        hash=$(sha256sum "$work/text" | cut -d ' ' -f 1)
        cp "$work/text" "$work/texts/$hash"
        # Relative to the crate, or to the tree for a committed text: no path of this machine is published.
        shown=${file#"$crate"/}
        echo "$name $version: ${shown#"$tree"/}" >>"$work/texts/$hash.from"
    done
    # Protocol descriptions compiled into code carry their own holders and, in places, another licence.
    find "$crate" -type f -name '*.xml' | sort | while IFS= read -r file; do
        notice=$(sed -n '/<copyright>/,/<\/copyright>/p' "$file" | sed -E 's/<\/?copyright>|<!\[CDATA\[|\]\]>//g')
        [[ -z $notice ]] || printf '\n%s %s: %s\n%s\n' "$name" "$version" "${file#"$crate"/}" "$notice"
    done >>"$work/xml"
    # KDE's blur protocol is LGPL although its crate declares MIT, and `winit` compiles it in (ADR-0038). The file
    # the statement names is the one `ci/release.sh publish` attaches.
    if [[ $name == wayland-protocols-plasma ]] &&
        grep -q 'SPDX-License-Identifier: LGPL' "$crate/plasma-wayland-protocols/src/protocols/blur.xml"; then
        cat >"$work/lgpl" <<LGPL
This binary uses KDE's blur protocol for Wayland, plasma-wayland-protocols src/protocols/blur.xml, as packaged in
the crate $name $version. Code generated from that file is part of the binary. The file and its use are
covered by the GNU Lesser General Public License, version 2.1 or later (LGPL-2.1-or-later), whatever the licence
the crate declares for itself; the licence text and the file's copyright notice are below. The source of the crate
is attached to this release, as $name-$version.crate, at
https://github.com/jaoppb/alloy/releases/tag/$tag
Its public source is also at
https://crates.io/api/v1/crates/$name/$version/download and
https://invent.kde.org/libraries/plasma-wayland-protocols
LGPL
    fi
    # ring states its holders at the top of each source file, not in its licence files.
    if [[ $name == ring ]]; then
        grep -rhE '^[ ]*(//|/\*|\*|#|;)?[ ]*Copyright ' "$crate"/{src,crypto,include,third_party} |
            sed -E 's/^[ ]*(\/\/|\/\*|\*|#|;)?[ ]*//; s/[ ]*(\*\/)?[ ]*$//' | sort -u >"$work/ring"
    fi
done <"$work/packages"
[[ $count -gt 0 ]] || die "found no third-party crate for $target"

{
    cat <<HEADER
Third-party notices for Alloy $tag, $target

Alloy is licensed under the Mozilla Public License 2.0 (LICENSE). The source code of this release is at
https://github.com/jaoppb/alloy/tree/$tag

The binary also holds the third-party code below, under the terms that follow. The source of each crate, the ones
under the Mozilla Public License included, can be downloaded from the address listed with it. The notices of the
Rust standard library, which is linked into the binary, are in RUST-STD-COPYRIGHT.html.
HEADER
    if [[ -s $work/lgpl ]]; then
        rule "Library under the GNU Lesser General Public License"
        cat "$work/lgpl"
    fi
    rule "Crates ($count)"
    cat "$work/crates"
    for from in "$work"/texts/*.from; do
        echo "$(head -n 1 "$from") ${from%.from}"
    done | sort | while read -r line; do
        text=${line##* }
        rule "$(cat "$text.from")"
        cat "$text"
    done
    rule "WHATWG named character references"
    cat "$data/whatwg.txt"
    if [[ -s $work/xml ]]; then
        rule "Copyright notices of the Wayland protocol descriptions"
        cat "$work/xml"
    fi
    if [[ -s ${work}/ring ]]; then
        rule "ring: copyright lines of its source files"
        cat "$work/ring"
    fi
} >"$out/THIRD-PARTY-NOTICES.txt"

# Shipped by the toolchain itself, for the standard library and everything it links.
std="$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html"
[[ -s $std ]] || die "the toolchain holds no $std"
install -m 644 "$std" "$out/RUST-STD-COPYRIGHT.html"
echo "third_party_notices: $count crates for $target"
