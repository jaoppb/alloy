#!/usr/bin/env bash
# purge-stale-caches — deletes Actions cache entries that no job restores any more (#357, #405, epic #154).
#
# Every `flake.nix`/`flake.lock`/`rust-toolchain.toml` change makes the nix-shell and cargo-cache actions save
# new entries (`nix-<os>-<entry>-<hash>` and `<os>-cargo-mold-<job>-<hash>-<lock-hash>`) and leave the previous
# generation behind, so stale ones pile up against the repository's 10 GiB Actions cache limit. This keeps, on
# `main`, only the entries of the current hash and drops the rest. It needs `actions: write`, so CI runs it only
# in a push-to-main job.
#
# Windows cargo entries are left to age out: that checkout uses CRLF, so its hash differs from the one computed
# on Linux, and those entries hold no `target/`.
#
# Usage: ci/purge_stale_caches.sh <current-flake-hash>   (needs GH_TOKEN; run inside a checkout)
set -euo pipefail

current_hash="${1:?usage: purge_stale_caches.sh <current-flake-hash>}"

# Deletes every `main` entry whose key starts with $1 and does not match the regex $2. Fails, deleting
# nothing under $1, if there are entries and none matches: every saver ran before this job, so the likelier
# cause is that the hash passed in no longer matches the one in the keys.
purge() {
	local prefix="$1" current="$2" cached_keys stale_keys key
	# Captured first so a failing `gh` call (missing permission, API error) fails the job under `set -e`.
	# `sort -u`: a key held by several cache versions is listed once per entry, but one delete removes them
	# all, so a second delete of it would get a 404.
	cached_keys="$(gh cache list --ref refs/heads/main --key "$prefix" --limit 100 --json key --jq '.[].key' | sort -u)"
	[ -n "$cached_keys" ] || return 0
	if ! grep -qE -- "$current" <<<"$cached_keys"; then
		echo "error: no '$prefix' entry matches '$current'; refusing to purge them all" >&2
		return 1
	fi
	stale_keys="$(printf '%s\n' "$cached_keys" | grep -vE -- "$current" || true)"

	printf '%s\n' "$stale_keys" | while read -r key; do
		[ -n "$key" ] || continue
		echo "deleting $key"
		gh cache delete "$key" --ref refs/heads/main
	done
}

purge nix- "-${current_hash}\$"
purge Linux-cargo-mold- "-${current_hash}-"
purge macOS-cargo-mold- "-${current_hash}-"
