#!/usr/bin/env bash
# Builds one app for one target and packs the release archive and its checksum.
# Used by .github/workflows/release.yml. Usage: VERSION=0.2.0 scripts/package-release.sh <app> <target>
set -euo pipefail
cd "$(dirname "$0")/.."
app="${1:?usage: scripts/package-release.sh <app> <target>}"
target="${2:?usage: scripts/package-release.sh <app> <target>}"
: "${VERSION:?set VERSION, for example 0.2.0}"

cargo build --release --locked -p "$app" --target "$target"
name="$app-v${VERSION}-${target}"
dir="apps/$app"
mkdir -p "$name"
cp "target/$target/release/$app" LICENSE "$dir/README.md" "$dir/assets/$app.desktop" "$dir/assets/icon.svg" "$name/"
cp -r "$dir/assets/icons" "$name/icons"
tar czf "$name.tar.gz" "$name"
shasum -a 256 "$name.tar.gz" > "$name.tar.gz.sha256"
