#!/usr/bin/env bash
# Runs the #391 scenarios. From the repository root, inside `nix develop path:.`, with sway started
# from `sway.conf` (see the report). usage: docs/reports/391/run.sh OUTPUT_DIRECTORY [SCENARIO...]
set -euo pipefail
here=$(dirname "$(readlink -f "$0")")
out=$(mkdir -p "$1" && readlink -f "$1")
shift
cargo build --profile profiling -p alloy
binary=$(readlink -f "${CARGO_TARGET_DIR:-target}/profiling/alloy")
fonts=$(nix build --inputs-from path:. nixpkgs#dejavu_fonts.minimal --no-link --print-out-paths)
XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-/run/user/$(id -u)}
SWAYSOCK=$(ls "$XDG_RUNTIME_DIR"/sway-ipc.*.sock)
export XDG_RUNTIME_DIR SWAYSOCK WAYLAND_DISPLAY=${WAYLAND_DISPLAY:-wayland-1}
python3 -I "$here/pages.py" "$out/pages" --serve 8391 &
server=$!
trap 'kill $server' EXIT
# Generating the images takes a few seconds; wait for the server, not a fixed time.
curl --fail --silent --output /dev/null --retry 60 --retry-delay 1 --retry-connrefused \
    http://127.0.0.1:8391/text.html
# A private mount namespace gives alloy a real font without installing one on the host.
bwrap --die-with-parent --dev-bind / / --tmpfs /usr/share --ro-bind "$fonts/share/fonts/truetype" /usr/share/fonts/TTF -- \
    python3 -I "$here/bench.py" "$binary" "$out" "$@"
