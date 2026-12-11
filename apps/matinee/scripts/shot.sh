#!/usr/bin/env bash
# Takes a screenshot on a hidden Hyprland output, so no window opens on a visible screen.
# Usage: [MATINEE_BIN=path] [SHOT_SIZE="W H"] scripts/shot.sh <out.png> [matinee args]
# Build first: cargo build --release -p matinee
set -euo pipefail
bin="${MATINEE_BIN:-$(cd "$(dirname "$0")/../../.." && pwd)/target/release/matinee}"
out=$(realpath -m "$1")
shift
# The args go through Hyprland's exec rule unquoted. A space or a shell character would split them
# and break the rule that keeps the window on the hidden output, so such args are refused.
for a in "$out" "$@"; do
  case "$a" in *[[:space:]\&\;\|\<\>\$\`\(\)]*) echo "no spaces or shell characters in args or paths, use a symlink: $a"; exit 2 ;; esac
done
mkdir -p "$(dirname "$out")"
rm -f "$out"
log="${out%.png}.log"
name="matinee-shot-$$"

cleanup() {
  [ -n "${pid:-}" ] && kill "$pid" 2>/dev/null || true
  hyprctl output remove "$name" >/dev/null 2>&1 || true
}
trap cleanup EXIT

hyprctl output create headless "$name" >/dev/null
sleep 0.5
ws=$(hyprctl monitors -j | jq -r --arg n "$name" '.[] | select(.name == $n and (.disabled | not)) | .activeWorkspace.id')
if [ -z "$ws" ] || [ "$ws" = "null" ]; then
  echo "headless output $name has no workspace, not launching"
  exit 1
fi

hyprctl dispatch "hl.dsp.exec_cmd([[exec $bin $* --screenshot $out > $log 2>&1]], { workspace = \"$ws silent\", float = true, size = \"${SHOT_SIZE:-1120 680}\" })" >/dev/null

for _ in $(seq 1 240); do
  pid=$(pgrep -f "matinee .*--screenshot $out" | head -1 || true)
  if [ -n "$pid" ]; then
    # Kills the app at once if its window shows on any monitor other than the hidden one.
    mon=$(hyprctl clients -j | jq -r --argjson p "$pid" '.[] | select(.pid == $p) | .monitor' | head -1)
    hidden=$(hyprctl monitors -j | jq -r --arg n "$name" '.[] | select(.name == $n) | .id')
    if [ -n "$mon" ] && [ "$mon" != "$hidden" ]; then
      echo "window landed on monitor $mon, killed"
      exit 1
    fi
  fi
  [ -s "$out" ] && break
  sleep 0.25
done
sleep 0.5
[ -s "$out" ] && echo "ok $out" || { echo "no screenshot, see $log"; exit 1; }
