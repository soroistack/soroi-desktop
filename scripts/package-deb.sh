#!/usr/bin/env bash
# Packs one app as a .deb for Debian 12+ and Ubuntu 24.04+, from the folder that
# scripts/package-release.sh leaves behind. Needs dpkg-deb and dpkg-shlibdeps (dpkg-dev).
# Usage: VERSION=0.2.0 scripts/package-deb.sh <app> [target]
set -euo pipefail
cd "$(dirname "$0")/.."
app="${1:?usage: scripts/package-deb.sh <app> [target]}"
target="${2:-x86_64-unknown-linux-gnu}"
: "${VERSION:?set VERSION, for example 0.2.0}"
revision="${DEB_REVISION:-1}"

dir="apps/$app"
control="$dir/packaging/deb/control"
from="$app-v${VERSION}-${target}"
[ -f "$control" ] || { echo "$control is missing" >&2; exit 1; }
[ -d "$from" ] || { echo "$from is missing: run scripts/package-release.sh first" >&2; exit 1; }
case "$target" in
  x86_64-*) arch=amd64 ;;
  aarch64-*) arch=arm64 ;;
  *) echo "no Debian architecture for $target" >&2; exit 1 ;;
esac

pkg="soroi-${app#soroi-}"
deb="${pkg}_${VERSION}-${revision}_${arch}.deb"
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
# mktemp makes the folder 0700. It becomes the "./" entry of the package, so it must be 0755.
chmod 755 "$root"

install -Dm755 "$from/$app" "$root/usr/bin/$app"
if [ -f "$from/$app.desktop" ]; then
  install -Dm644 "$from/$app.desktop" "$root/usr/share/applications/$app.desktop"
  for s in 32 48 64 128 256 512; do
    install -Dm644 "$from/icons/$app-$s.png" "$root/usr/share/icons/hicolor/${s}x${s}/apps/$app.png"
  done
  install -Dm644 "$from/icon.svg" "$root/usr/share/icons/hicolor/scalable/apps/$app.svg"
fi
if [ -f "$from/$app.shortcuts" ]; then
  install -Dm644 "$from/$app.shortcuts" "$root/usr/share/beacon/shortcuts/$app.shortcuts"
fi
for f in "$from"/*.policy; do
  if [ -f "$f" ]; then install -Dm644 "$f" "$root/usr/share/polkit-1/actions/$(basename "$f")"; fi
done
for f in "$from"/*.service; do
  if [ -f "$f" ]; then install -Dm644 "$f" "$root/usr/share/dbus-1/services/$(basename "$f")"; fi
done
# Shared libraries the app loads itself, like PDF's PDFium. The app finds them in ../lib/<app>.
if [ -d "$from/lib" ]; then
  for f in "$from"/lib/*.so; do install -Dm644 "$f" "$root/usr/lib/$app/$(basename "$f")"; done
  for f in "$from"/lib/LICENSE.*; do
    if [ -f "$f" ]; then install -Dm644 "$f" "$root/usr/share/doc/$pkg/$(basename "$f")"; fi
  done
fi
if [ -d "$from/extension" ]; then
  mkdir -p "$root/usr/share/$app"
  cp -r "$from/extension" "$root/usr/share/$app/extension"
fi
# Debian builds every PAM service on the common-* files, not on login.
if [ "$app" = latch ]; then
  install -dm755 "$root/etc/pam.d"
  printf '# PAM configuration for the Latch lock screen.\n@include common-auth\n' > "$root/etc/pam.d/latch"
fi
install -Dm644 "$from/LICENSE" "$root/usr/share/doc/$pkg/copyright"
install -Dm644 "$from/README.md" "$root/usr/share/doc/$pkg/README.md"

# dpkg-shlibdeps finds the packages of the libraries the binary links. It wants a debian/control.
work=$(mktemp -d)
mkdir "$work/debian"
printf 'Source: %s\n\nPackage: %s\nArchitecture: any\n' "$pkg" "$pkg" > "$work/debian/control"
# It warns that the binary is not under debian/<package>, which does not matter here.
shlibs=$(cd "$work" && dpkg-shlibdeps -O "$root/usr/bin/$app" 2> >(grep -v 'should already be installed' >&2) |
  sed -n 's/^shlibs:Depends=//p')
rm -rf "$work"

# winit loads the Wayland, X11, xkbcommon and EGL libraries with dlopen, so dpkg-shlibdeps misses them.
gui="libegl1, libgl1, libwayland-client0, libwayland-cursor0, libwayland-egl1, libxkbcommon0, libxkbcommon-x11-0, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxrandr2"
own=$(sed -n 's/^Depends: //p' "$control")
own="${own//\$\{gui:Depends\}/$gui}"
depends="$shlibs"
# A package that dpkg-shlibdeps found already has its version, so it is not listed again.
IFS=',' read -ra items <<< "$own"
for item in "${items[@]}"; do
  item="${item# }"
  name="${item%% *}"
  if [[ -n "$item" && ", $shlibs," != *", $name "* && ", $shlibs," != *", $name,"* ]]; then depends="$depends, $item"; fi
done

mkdir -p "$root/DEBIAN"
{
  echo "Package: $pkg"
  echo "Version: ${VERSION}-${revision}"
  echo "Architecture: $arch"
  echo "Maintainer: Soroi Desktop <kaareloun@users.noreply.github.com>"
  echo "Installed-Size: $(du -sk "$root" | cut -f1)"
  echo "Depends: $depends"
  grep -E '^(Section|Recommends|Suggests):' "$control" || true
  echo "Priority: optional"
  # The site calls Notes "notes".
  if [ "$app" = soroi-setup ]; then echo "Homepage: https://desktop.soroi.dev"; else echo "Homepage: https://desktop.soroi.dev/${app#soroi-}"; fi
  grep '^Description:' "$control"
} > "$root/DEBIAN/control"
if [ -d "$root/etc" ]; then
  (cd "$root" && find etc -type f | sed 's|^|/|') > "$root/DEBIAN/conffiles"
fi

dpkg-deb --root-owner-group -Zxz --build "$root" "$deb" >/dev/null
if command -v sha256sum >/dev/null; then sha256sum "$deb" > "$deb.sha256"; else shasum -a 256 "$deb" > "$deb.sha256"; fi
echo "$deb"
