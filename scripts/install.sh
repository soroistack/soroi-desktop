#!/usr/bin/env bash
# Builds one app and installs it for this user: ~/.local/bin, the desktop file and the icons.
# Usage: scripts/install.sh <app>
set -euo pipefail
cd "$(dirname "$0")/.."
app="${1:?usage: scripts/install.sh <app>, for example beacon}"
dir="apps/$app"
[ -d "$dir" ] || { echo "No app named $app in apps/." >&2; exit 1; }

# Rove and Twofold link the Chromium library in ../lib/<app> next to the binary.
if [ -x "$dir/scripts/fetch-cef.sh" ]; then
  export CEF_PATH="$HOME/.local/lib/$app"
  "$dir/scripts/fetch-cef.sh" "$CEF_PATH"
fi
cargo build --release -p "$app"
install -Dm755 "target/release/$app" "$HOME/.local/bin/$app"
# Twofold shows web pages in a program of its own.
if [ -f "target/release/$app-web" ]; then install -Dm755 "target/release/$app-web" "$HOME/.local/bin/$app-web"; fi
# PDF loads PDFium from ../lib/soroi-pdf next to its binary.
if [ -x "$dir/scripts/fetch-pdfium.sh" ]; then
  host=$(rustc -vV | sed -n 's/host: //p')
  "$dir/scripts/fetch-pdfium.sh" "$host" target/pdfium
  for f in target/pdfium/lib/libpdfium.*; do install -Dm644 "$f" "$HOME/.local/lib/$app/$(basename "$f")"; done
fi
# Command-line apps like soroi-setup have no desktop file and no icons.
if [ -f "$dir/assets/$app.desktop" ]; then
  install -Dm644 "$dir/assets/$app.desktop" "$HOME/.local/share/applications/$app.desktop"
  for s in 32 48 64 128 256 512; do
    install -Dm644 "$dir/assets/icons/$app-$s.png" "$HOME/.local/share/icons/hicolor/${s}x${s}/apps/$app.png"
  done
  install -Dm644 "$dir/assets/icon.svg" "$HOME/.local/share/icons/hicolor/scalable/apps/$app.svg"
fi
# Secrets ships its browser extension. The app finds it in ~/.local/share/<app>/extension.
if [ -x "$dir/extension/build.sh" ]; then
  "$dir/extension/build.sh" >/dev/null
  rm -rf "$HOME/.local/share/$app/extension"
  mkdir -p "$HOME/.local/share/$app"
  cp -r "$dir/extension/dist" "$HOME/.local/share/$app/extension"
fi
echo "Installed $HOME/.local/bin/$app"
