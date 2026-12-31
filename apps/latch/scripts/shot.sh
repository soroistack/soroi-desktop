#!/usr/bin/env bash
# Draws the README screenshots with `latch --preview`. Nothing locks, and no window opens.
# A generated gradient stands in for a wallpaper, so no personal file goes into the repo.
# Usage: scripts/shot.sh [out-dir]. Build first: cargo build --release -p latch
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
bin="$here/../../target/release/latch"
out="$(realpath -m "${1:-$here/docs}")"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$out"

cat > "$tmp/wall.svg" <<'SVG'
<svg xmlns="http://www.w3.org/2000/svg" width="1920" height="1080">
  <defs>
    <linearGradient id="sky" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#26233a"/><stop offset="0.55" stop-color="#31748f"/><stop offset="1" stop-color="#191724"/>
    </linearGradient>
  </defs>
  <rect width="1920" height="1080" fill="url(#sky)"/>
  <circle cx="1240" cy="430" r="150" fill="#ebbcba" opacity="0.8"/>
  <path d="M0 760 L380 520 L700 720 L1060 480 L1480 760 L1920 560 L1920 1080 L0 1080 Z" fill="#1f1d2e"/>
</svg>
SVG
rsvg-convert "$tmp/wall.svg" -o "$tmp/wall.png"
echo "Small steps every day add up to a long way." > "$tmp/quotes.md"
printf 'wallpaper = %s\nquotes = %s\ntheme = rose-pine\n' "$tmp/wall.png" "$tmp/quotes.md" > "$tmp/settings"

LATCH_SETTINGS="$tmp/settings" "$bin" --preview "$out/lock.png" --size 1280x720 --state typing
LATCH_SETTINGS="$tmp/settings" "$bin-agent" --preview "$out/agent.png" --scale 2 --state typing
echo "Wrote $out/lock.png and $out/agent.png"
