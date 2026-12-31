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
cp "target/$target/release/$app" LICENSE "$dir/README.md" "$name/"
# Twofold shows web pages in a program of its own.
if [ -f "target/$target/release/$app-web" ]; then cp "target/$target/release/$app-web" "$name/"; fi
if [[ "$target" == *linux* && -f "target/$target/release/$app-agent" ]]; then cp "target/$target/release/$app-agent" "$name/"; fi
# Command-line apps like soroi-setup have no desktop file and no icons.
if [ -f "$dir/assets/$app.desktop" ]; then
  cp "$dir/assets/$app.desktop" "$dir/assets/icon.svg" "$name/"
  cp -r "$dir/assets/icons" "$name/icons"
fi
# PDF loads PDFium from lib/ next to its binary. Packages install it to lib/<app>.
if [ -x "$dir/scripts/fetch-pdfium.sh" ]; then
  "$dir/scripts/fetch-pdfium.sh" "$target" "$name"
  rm -f "$name/lib/.pdfium-sum"
fi
# Apps with a root helper, like Standby, ship a polkit policy. Tidings ships a D-Bus service file.
for extra in "$dir"/assets/*.policy "$dir"/assets/*.service; do
  if [ -f "$extra" ]; then cp "$extra" "$name/"; fi
done
# Secrets ships its browser extension. The app finds it in ../share/<app>/extension.
if [ -x "$dir/extension/build.sh" ]; then
  "$dir/extension/build.sh" >/dev/null
  cp -r "$dir/extension/dist" "$name/extension"
fi
tar czf "$name.tar.gz" "$name"
# macOS has shasum. The Debian build container has only sha256sum.
if command -v sha256sum >/dev/null; then sha256sum "$name.tar.gz" > "$name.tar.gz.sha256"; else shasum -a 256 "$name.tar.gz" > "$name.tar.gz.sha256"; fi
