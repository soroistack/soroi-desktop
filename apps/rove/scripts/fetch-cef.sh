#!/usr/bin/env bash
# Puts libcef.so into a folder, to link Rove on a system without a cef package, such as the release build.
# Usage: apps/rove/scripts/fetch-cef.sh <folder>
set -euo pipefail
out="${1:?usage: apps/rove/scripts/fetch-cef.sh <folder>}"
name="cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_linux64_minimal"
sum="c3000d1c405d083ecc8607908a1c211a1ea069c208a129de32d1fdf462381085"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
curl -fsSL --retry 3 -o "$work/cef.tar.bz2" "https://cef-builds.spotifycdn.com/${name//+/%2B}.tar.bz2"
echo "$sum  $work/cef.tar.bz2" | sha256sum -c -
tar xjf "$work/cef.tar.bz2" -C "$work" "$name/Release/libcef.so"
install -Dm755 "$work/$name/Release/libcef.so" "$out/libcef.so"
