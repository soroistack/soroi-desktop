#!/usr/bin/env bash
# Takes a screenshot on a hidden Hyprland output, so no window shows on a real screen.
# Usage: scripts/shot.sh <out.png> [burrow args]. Build first: cargo build --release -p burrow (or set BIN).
# SIZE="1100 760" scripts/shot.sh ... sets the window size.
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
bin=$(realpath -m "${BIN:-$root/target/release/burrow}")
out=$(realpath -m "$1")
shift
mkdir -p "$(dirname "$out")"
rm -f "$out"
log="${out%.png}.log"
name="burrow-shot-$$"

hyprctl output create headless "$name" >/dev/null
cleanup() {
  pkill -f "burrow --screenshot $out" 2>/dev/null || true
  hyprctl output remove "$name" >/dev/null 2>&1 || true
}
trap cleanup EXIT
sleep 0.5
mon=$(hyprctl monitors -j | jq -r --arg n "$name" '.[] | select(.name == $n and (.disabled | not)) | .id')
ws=$(hyprctl monitors -j | jq -r --arg n "$name" '.[] | select(.name == $n) | .activeWorkspace.id')
if [ -z "$mon" ] || [ -z "$ws" ] || [ "$ws" = "null" ]; then
  echo "headless output $name is not ready, not launching"
  exit 1
fi
# Headless outputs start at scale 2. Screenshots use scale 1, like a desktop monitor.
hyprctl dispatch "function() hl.monitor({ output = \"$name\", mode = \"1920x1080@60\", position = \"auto\", scale = 1 }) end" >/dev/null
sleep 0.3

hyprctl dispatch "hl.dsp.exec_cmd([[exec $bin --screenshot $out $* > $log 2>&1]], { workspace = \"$ws silent\", float = true, size = \"${SIZE:-1360 860}\", no_initial_focus = true })" >/dev/null
for _ in $(seq 1 240); do
  [ -s "$out" ] && break
  # A window of ours on any other monitor is killed at once.
  stray=$(hyprctl clients -j | jq -r --argjson m "$mon" '.[] | select((.class == "burrow" or .class == "burrow-picker") and .monitor != $m) | .pid')
  if [ -n "$stray" ]; then
    kill $stray 2>/dev/null || true
    echo "window left the hidden output, killed it"
    exit 1
  fi
  sleep 0.5
done
sleep 0.5
[ -s "$out" ] && echo "ok $out" || { echo "no screenshot, see $log"; exit 1; }
