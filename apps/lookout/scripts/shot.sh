#!/usr/bin/env bash
# Takes a screenshot on Hyprland without taking keyboard focus.
# Usage: scripts/shot.sh <out.png> [lookout args]. Build first: cargo build --release -p lookout
set -euo pipefail
bin="$(cd "$(dirname "$0")/../../.." && pwd)/target/release/lookout"
out=$(realpath -m "$1")
shift
mkdir -p "$(dirname "$out")"
rm -f "$out"
log="${out%.png}.log"
# Hyprland does not draw windows on hidden workspaces, so the window must be visible.
hyprctl dispatch "hl.dsp.exec_cmd(\"sh -c '$bin --screenshot $out $* > $log 2>&1'\", { float = true, size = \"1360 860\", no_initial_focus = true, no_focus = true })" >/dev/null
for _ in $(seq 1 60); do
  [ -s "$out" ] && break
  sleep 0.5
done
sleep 1
pkill -f "lookout --screenshot $out" || true
[ -s "$out" ] && echo "ok $out" || { echo "no screenshot, see $log"; exit 1; }
