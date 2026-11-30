#!/usr/bin/env bash
# Runs the daemon on a private D-Bus and a hidden Hyprland headless output, sends sample notifications and takes a
# screenshot of the popups with grim. Your own notifications, history and settings stay untouched.
# Usage: scripts/popups.sh <out.png> [theme]. Build first: cargo build -p tidings (or set BIN).
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
export BIN=$(realpath -m "${BIN:-$root/target/debug/tidings}")
export OUT=$(realpath -m "$1")
export THEME="${2:-rose-pine}"
export NAME="tidings-pop-$$"
export HOOK="${HOOK:-}"
mkdir -p "$(dirname "$OUT")"
rm -f "$OUT"
home=$(mktemp -d)
export XDG_DATA_HOME="$home/data" XDG_CONFIG_HOME="$home/config"
mkdir -p "$XDG_CONFIG_HOME/tidings"
echo "theme=$THEME" > "$XDG_CONFIG_HOME/tidings/settings"

hyprctl output create headless "$NAME" >/dev/null
cleanup() {
  hyprctl output remove "$NAME" >/dev/null 2>&1 || true
  rm -rf "$home"
}
trap cleanup EXIT
sleep 0.5
if [ "$(hyprctl monitors -j | jq -r --arg n "$NAME" '.[] | select(.name == $n) | .disabled')" != "false" ]; then
  echo "headless output $NAME is not on, not launching"
  exit 1
fi

dbus-run-session -- bash -euo pipefail -c '
  "$BIN" daemon --output "$NAME" > "${OUT%.png}.log" 2>&1 &
  pid=$!
  trap "kill $pid 2>/dev/null || true" EXIT
  sleep 1
  if [ -n "$HOOK" ]; then
    source "$HOOK"
  else
    notify-send -a Volume -e -h string:x-canonical-private-synchronous:volume -h int:value:64 -t 60000 "Built-in speakers"
    notify-send -a Battery -u critical "Battery low" "12% left. Plug in the charger soon."
    notify-send -a Calendar -t 60000 -A join="Join call" -A snooze=Snooze "Design review in 10 minutes" "Room 3 and on Meet. Bring the onboarding flow." >/dev/null &
    sleep 0.2
    notify-send -a Messages -t 60000 -A default=Open -A reply=Reply "Mari Tamm" "Are we still on for lunch? I booked the table at 12:30, and Jaan joins us after the meeting." >/dev/null &
    sleep 1
  fi
  grim -o "$NAME" "$OUT"
'
echo "ok $OUT"
