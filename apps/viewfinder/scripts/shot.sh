#!/usr/bin/env bash
# Takes a screenshot on a hidden Hyprland headless output, so no window shows on a real screen.
# Usage: scripts/shot.sh <out.png> [viewfinder args], e.g. edit sample.png --sample. Build first: cargo build -p viewfinder (or set BIN).
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
bin=$(realpath -m "${BIN:-$root/target/debug/viewfinder}")
out=$(realpath -m "$1")
shift
mkdir -p "$(dirname "$out")"
rm -f "$out"
log="${out%.png}.log"
name="viewfinder-shot-$$"

hyprctl output create headless "$name" >/dev/null
cleanup() {
  [ -n "${pid:-}" ] && kill "$pid" 2>/dev/null || true
  hyprctl output remove "$name" >/dev/null 2>&1 || true
}
trap cleanup EXIT

mon=$(hyprctl monitors -j | jq -c --arg n "$name" '.[] | select(.name == $n)')
ws=$(jq -r '.activeWorkspace.id // empty' <<<"$mon")
mon_id=$(jq -r '.id // empty' <<<"$mon")
if [ -z "$ws" ] || [ -z "$mon_id" ] || [ "$(jq -r '.disabled' <<<"$mon")" = "true" ]; then
  echo "headless output $name has no workspace, not launching"
  exit 1
fi

args="$*"
hyprctl dispatch "hl.dsp.exec_cmd([[exec $bin $args --screenshot $out > $log 2>&1]], { workspace = \"$ws silent\", float = true, size = \"${SIZE:-1280 820}\", no_initial_focus = true, no_focus = true })" >/dev/null

for _ in $(seq 1 120); do
  pid=$(pgrep -f -n -- "--screenshot $out" || true)
  if [ -n "$pid" ]; then
    # The window must stay on the headless output. Anywhere else, it dies at once.
    where=$(hyprctl clients -j | jq -r --argjson p "$pid" '.[] | select(.pid == $p) | .monitor' | head -1)
    if [ -n "$where" ] && [ "$where" != "$mon_id" ]; then
      echo "window landed on monitor $where, killed"
      exit 1
    fi
  fi
  [ -s "$out" ] && break
  sleep 0.25
done
sleep 0.5
[ -s "$out" ] && echo "ok $out" || { echo "no screenshot, see $log"; exit 1; }
