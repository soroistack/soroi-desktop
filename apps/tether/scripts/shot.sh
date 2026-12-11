#!/usr/bin/env bash
# Takes a screenshot on a hidden Hyprland output, so no window shows on a real screen.
# Usage: scripts/shot.sh <out.png> [tether args]. Build first: cargo build --release -p tether
# SIZE="1360 860" sets the window size. TETHER_SHOT_ACTIONS runs Kitty actions first, split by ";".
set -euo pipefail
bin="$(cd "$(dirname "$0")/../../.." && pwd)/target/release/tether"
out=$(realpath -m "$1")
shift
mkdir -p "$(dirname "$out")"
rm -f "$out"
log="${out%.png}.log"
name="tether-shot-$$"

hyprctl output create headless "$name" >/dev/null
cleanup() {
  pkill -f "tether --screenshot $out" 2>/dev/null || true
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

# Hyprland starts the app with its own environment, so TETHER_* and WGPU_* settings go on the command line.
envs=""
while IFS='=' read -r k v; do envs+="$k=$(printf %q "$v") "; done < <(env | grep -E "^(TETHER_[A-Z_]+|WGPU_[A-Z_]+)=" || true)
hyprctl dispatch "hl.dsp.exec_cmd([[exec env $envs $bin --screenshot $out $* > $log 2>&1]], { workspace = \"$ws silent\", float = true, size = \"${SIZE:-1100 700}\", no_initial_focus = true })" >/dev/null
for i in $(seq 1 240); do
  [ -s "$out" ] && break
  if [ "$i" -gt 6 ] && ! pgrep -f -- "tether --screenshot $out" >/dev/null; then
    sleep 0.5
    break
  fi
  # A window of ours on any other monitor is killed at once.
  stray=$(hyprctl clients -j | jq -r --argjson m "$mon" '.[] | select(.class == "tether" and .monitor != $m) | .pid')
  if [ -n "$stray" ]; then
    kill $stray 2>/dev/null || true
    echo "window left the hidden output, killed it"
    exit 1
  fi
  sleep 0.5
done
sleep 0.5
[ -s "$out" ] && echo "ok $out" || { echo "no screenshot, see $log"; exit 1; }
