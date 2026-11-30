#!/usr/bin/env bash
# Takes a screenshot on a hidden Hyprland output, so no window opens on a visible screen.
# Usage: scripts/shot.sh <out.png> [soroi-notes args]. Build first: cargo build --release -p soroi-notes
set -euo pipefail
# NOTES_BIN runs a wrapper instead, for example one that sets XDG_CONFIG_HOME to a test account.
bin="${NOTES_BIN:-$(cd "$(dirname "$0")/../../.." && pwd)/target/release/soroi-notes}"
out=$(realpath -m "$1")
shift
mkdir -p "$(dirname "$out")"
rm -f "$out"
log="${out%.png}.log"
name="notes-shot-$$"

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

hyprctl dispatch "hl.dsp.exec_cmd([[exec $bin --screenshot $out $* > $log 2>&1]], { workspace = \"$ws silent\", float = true, size = \"1240 820\" })" >/dev/null

for _ in $(seq 1 80); do
  pid=$(pgrep -f "soroi-notes --screenshot $out" | head -1 || true)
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
