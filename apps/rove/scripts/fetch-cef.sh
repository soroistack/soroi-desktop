#!/usr/bin/env bash
# Puts the Chromium library of Rove and its files into a folder. .github/workflows/chromium.yml builds them.
# Usage: apps/rove/scripts/fetch-cef.sh <folder>
set -euo pipefail
out="${1:?usage: apps/rove/scripts/fetch-cef.sh <folder>}"
name="rove-cef-158.0.7-1"
sum="6378c4cb778a9af46384bfb98e373c8e3147c4e1789c5ad4d731750fcb917d00"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
curl -fsSL --retry 3 -o "$work/cef.tar.xz" "https://github.com/soroistack/soroi-desktop/releases/download/$name/$name-x86_64.tar.xz"
echo "$sum  $work/cef.tar.xz" | sha256sum -c -
mkdir -p "$out"
tar xJf "$work/cef.tar.xz" -C "$out" --strip-components=1
