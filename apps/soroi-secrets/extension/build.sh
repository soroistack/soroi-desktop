#!/usr/bin/env bash
# Writes dist/chrome and dist/firefox from src/ and the browser's manifest.
set -euo pipefail
cd "$(dirname "$0")"

rm -rf dist
for browser in chrome firefox; do
  out="dist/$browser"
  mkdir -p "$out"
  cp -R src/. "$out/"
  cp "manifest.$browser.json" "$out/manifest.json"
  echo "built $out"
done
