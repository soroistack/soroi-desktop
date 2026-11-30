#!/usr/bin/env bash
# Runs Skyline on a hidden Hyprland headless output and takes a screenshot of it with grim.
# A layer surface stays on the output it was made for, so nothing shows on a real screen.
# Usage: scripts/shot.sh <out.png> [skyline args, e.g. --demo]. Build first: cargo build -p skyline (or set BIN).
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
bin=$(realpath -m "${BIN:-$root/target/debug/skyline}")
out=$(realpath -m "$1")
shift
mkdir -p "$(dirname "$out")"
rm -f "$out"
name="skyline-shot-$$"

hyprctl output create headless "$name" >/dev/null
cleanup() {
  [ -n "${pid:-}" ] && kill "$pid" 2>/dev/null || true
  hyprctl output remove "$name" >/dev/null 2>&1 || true
}
trap cleanup EXIT
sleep 0.5

if [ "$(hyprctl monitors -j | jq -r --arg n "$name" '.[] | select(.name == $n) | .disabled')" != "false" ]; then
  echo "headless output $name is not on, not launching"
  exit 1
fi

"$bin" --output "$name" "$@" > "${out%.png}.log" 2>&1 &
pid=$!
sleep "${WAIT:-3}"
grim -o "$name" "$out"
echo "ok $out"
