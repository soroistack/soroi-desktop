#!/usr/bin/env bash
# Puts the PDFium library for one target into <out>/lib. PDF renders, reads and writes PDFs with it.
# The build is pinned to the PDFium API that pdfium-render's "pdfium_8179" feature expects, and every
# archive is checked against its sha256 before it is unpacked.
# Usage: apps/soroi-pdf/scripts/fetch-pdfium.sh <target> <out>
set -euo pipefail
target="${1:?usage: fetch-pdfium.sh <target> <out>}"
out="${2:?usage: fetch-pdfium.sh <target> <out>}"
release="chromium/8179"
case "$target" in
  x86_64-unknown-linux-gnu) asset=pdfium-linux-x64 sum=b4766a6bf2856efbcc6c3cc7d6ae9022bdc6bb36ddc1acdd92d1f1873f773f4b lib=libpdfium.so ;;
  aarch64-unknown-linux-gnu) asset=pdfium-linux-arm64 sum=18bb6d568257b28d14f6c3b8bfb48caf73d4615b319ca4d43b424c2a03431d9f lib=libpdfium.so ;;
  aarch64-apple-darwin) asset=pdfium-mac-arm64 sum=44b7c6f55dd33454d0909728bd0adf6c86a8e141b36f07a6b6f50e228e1dfb46 lib=libpdfium.dylib ;;
  x86_64-apple-darwin) asset=pdfium-mac-x64 sum=b29bbfe37efcad5b443fa3556c0485ec96fc1992d5b19d84df49d48fbed1d0d2 lib=libpdfium.dylib ;;
  *) echo "No PDFium build for $target" >&2; exit 1 ;;
esac
if [ -f "$out/lib/$lib" ] && [ "$(cat "$out/lib/.pdfium-sum" 2>/dev/null)" = "$sum" ]; then exit 0; fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
curl -fsSL -o "$work/pdfium.tgz" "https://github.com/bblanchon/pdfium-binaries/releases/download/$release/$asset.tgz"
got=$( (command -v sha256sum >/dev/null && sha256sum "$work/pdfium.tgz" || shasum -a 256 "$work/pdfium.tgz") | cut -d' ' -f1)
[ "$got" = "$sum" ] || { echo "PDFium archive has the wrong checksum: $got" >&2; exit 1; }
mkdir "$work/x"
tar -xzf "$work/pdfium.tgz" -C "$work/x" "lib/$lib" LICENSE
mkdir -p "$out/lib"
install -m644 "$work/x/lib/$lib" "$out/lib/$lib"
install -m644 "$work/x/LICENSE" "$out/lib/LICENSE.pdfium"
echo "$sum" > "$out/lib/.pdfium-sum"
