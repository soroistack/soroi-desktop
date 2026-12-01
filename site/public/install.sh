#!/bin/sh
# Installs released Soroi Desktop apps for this user, without root:
#   curl -fsSL https://desktop.soroi.dev/install.sh | sh -s -- lookout beacon
# The binary goes to ~/.local/bin, the desktop file and the icons to ~/.local/share.
# Every archive comes from the GitHub release and must match its SHA-256 file.
set -eu

SITE="https://desktop.soroi.dev"
RELEASES="https://github.com/soroistack/soroi-desktop/releases/download"
TARGET="x86_64-unknown-linux-gnu"
APPS="backdrop beacon burrow dayglass earshot headroom lineup lookout manifest moorings pinhole skyline tailor tidings uplink viewfinder"

say() { printf '%s\n' "$*"; }
fail() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

# Says why an app cannot be installed this way. Prints nothing for the apps that can.
refusal() {
  case "$1" in
    latch) say "latch needs a file in /etc/pam.d, and only root can write it. Use the AUR package." ;;
    standby) say "standby needs a polkit policy, and only root can write it. Use the AUR package." ;;
    upkeep) say "upkeep works with pacman, so it runs only on Arch Linux. Use the AUR package." ;;
    notes | soroi-notes) say "notes has no release yet. Build it from source: $SITE/notes" ;;
    *)
      for known in $APPS; do
        if [ "$known" = "$1" ]; then return 0; fi
      done
      say "there is no app named '$1'."
      ;;
  esac
}

# The programs an app uses that a distribution may not have.
also_needs() {
  case "$1" in
    backdrop) say "awww" ;;
    lineup) say "Hyprland" ;;
    tailor) say "Hyprland and brightnessctl" ;;
    uplink) say "NetworkManager" ;;
    viewfinder) say "Hyprland, grim, wf-recorder, ffmpeg and wl-clipboard" ;;
  esac
}

# The dynamic linker of this computer tells what the binary lacks here: a newer glibc, or a library.
check_runs_here() {
  lacks=$(LC_ALL=C ldd "$2" 2>&1 | grep 'not found' || true)
  if [ -z "$lacks" ]; then return 0; fi
  glibc=$(say "$lacks" | sed -n 's/.*GLIBC_\([0-9.]*\).*/\1/p' | sort -u | tail -n 1)
  if [ -n "$glibc" ]; then
    have=$(getconf GNU_LIBC_VERSION 2>/dev/null | cut -d ' ' -f 2)
    fail "$1 needs glibc $glibc, and this system has ${have:-an older one}. Build it from source: $SITE/$1"
  fi
  fail "$1 needs libraries that are not installed: $(say "$lacks" | awk '{ print $1 }' | sort -u | tr '\n' ' ')"
}

install_app() {
  app="$1"
  version=$(sed -n "s/^ *\"$app\": *\"\([0-9][0-9.]*\)\".*/\1/p" "$tmp/versions.json")
  if [ -z "$version" ]; then fail "$app has no released version."; fi
  name="$app-v$version-$TARGET"
  say "Downloading $app $version"
  for file in "$name.tar.gz" "$name.tar.gz.sha256"; do
    curl -fsSL --proto '=https' -o "$tmp/$file" "$RELEASES/$app-v$version/$file" || fail "the download of $file failed."
  done
  wanted=$(cut -d ' ' -f 1 "$tmp/$name.tar.gz.sha256")
  got=$(sha256sum "$tmp/$name.tar.gz" | cut -d ' ' -f 1)
  if [ -z "$wanted" ] || [ "$wanted" != "$got" ]; then fail "the checksum of $name.tar.gz is wrong. Nothing of $app was installed."; fi
  tar -xzf "$tmp/$name.tar.gz" -C "$tmp"
  from="$tmp/$name"
  check_runs_here "$app" "$from/$app"

  data="${XDG_DATA_HOME:-$HOME/.local/share}"
  install -Dm755 "$from/$app" "$bin/$app"
  if [ -f "$from/$app.desktop" ]; then
    install -Dm644 "$from/$app.desktop" "$data/applications/$app.desktop"
    for size in 32 48 64 128 256 512; do
      install -Dm644 "$from/icons/$app-$size.png" "$data/icons/hicolor/${size}x$size/apps/$app.png"
    done
    install -Dm644 "$from/icon.svg" "$data/icons/hicolor/scalable/apps/$app.svg"
  fi
  say "Installed $bin/$app"
  needs=$(also_needs "$app")
  if [ -n "$needs" ]; then say "  $app also needs $needs."; fi
}

main() {
  if [ "$#" -eq 0 ]; then
    say "Usage: curl -fsSL $SITE/install.sh | sh -s -- <app> ..."
    say "Apps: $APPS"
    say "Not this way: latch, standby, upkeep and notes. See $SITE"
    exit 1
  fi
  if [ "$(id -u)" -eq 0 ]; then fail "run it as your own user, not as root."; fi
  if [ "$(uname -s)" != Linux ]; then fail "this script is for Linux. For macOS see $SITE"; fi
  if [ "$(uname -m)" != x86_64 ]; then fail "the releases are for x86_64, and this computer is $(uname -m). Build from source: $SITE"; fi
  for tool in curl tar sha256sum install ldd; do
    command -v "$tool" >/dev/null 2>&1 || fail "$tool is not installed."
  done
  getconf GNU_LIBC_VERSION >/dev/null 2>&1 || fail "the releases need glibc, and this system does not use it. Build from source: $SITE"

  bin="$HOME/.local/bin"
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  trap 'exit 1' HUP INT TERM

  refused=""
  wanted_apps=""
  for app in "$@"; do
    why=$(refusal "$app")
    if [ -n "$why" ]; then
      refused="$refused
  $why"
    else
      wanted_apps="$wanted_apps $app"
    fi
  done

  if [ -n "$wanted_apps" ]; then
    curl -fsSL --proto '=https' -o "$tmp/versions.json" "$SITE/versions.json" || fail "could not read the versions from $SITE."
    for app in $wanted_apps; do install_app "$app"; done
    case ":$PATH:" in
      *":$bin:"*) ;;
      *)
        say ""
        say "$bin is not in your PATH. Add this line to ~/.profile and log in again:"
        # shellcheck disable=SC2016
        say '  export PATH="$HOME/.local/bin:$PATH"'
        ;;
    esac
  fi
  if [ -n "$refused" ]; then
    printf '\nNot installed:%s\n' "$refused" >&2
    exit 1
  fi
}

# The call is the last line, so a cut-off download runs nothing.
main "$@"
