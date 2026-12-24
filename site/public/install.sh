#!/bin/sh
# Installs released Soroi Desktop apps for this user, without root:
#   curl -fsSL https://desktop.soroi.dev/install.sh | sh -s -- lookout beacon
# The binary goes to ~/.local/bin, the desktop file and the icons to ~/.local/share.
# On Debian and Ubuntu, --deb adds the Soroi apt repository and installs the packages from it,
# so `apt upgrade` updates them later:
#   curl -fsSL https://desktop.soroi.dev/install.sh | sh -s -- --deb lookout beacon
# Every archive comes from the GitHub release and must match its SHA-256 file. apt checks the
# packages against the signed repository.
set -eu

SITE="https://desktop.soroi.dev"
RELEASES="https://github.com/soroistack/soroi-desktop/releases/download"
TARGET="x86_64-unknown-linux-gnu"
APT_REPO="https://apt.soroi.dev"
KEYRING="/usr/share/keyrings/soroi-archive-keyring.gpg"
SOURCES="/etc/apt/sources.list.d/soroi.sources"
APPS="backdrop beacon bough burrow dayglass earshot gangway headroom lineup lookout mailroom manifest matinee moorings pinhole skyline soroi-dispatch soroi-docs soroi-mcp soroi-notes soroi-pdf soroi-photos soroi-secrets soroi-sheets soroi-time swarm tailor tether tidings uplink viewfinder"
# A package can write files only root may write, and apt brings the dependencies.
DEB_APPS="$APPS latch standby upkeep soroi-setup"
deb=0

say() { printf '%s\n' "$*"; }
fail() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

# Says why an app cannot be installed this way. Prints nothing for the apps that can.
refusal() {
  if [ "$deb" = 1 ]; then
    for known in $DEB_APPS; do
      if [ "$known" = "$1" ]; then return 0; fi
    done
  fi
  case "$1" in
    latch) say "latch needs a file in /etc/pam.d, and only root can write it. Use the AUR package, or --deb on Debian and Ubuntu." ;;
    standby) say "standby needs a polkit policy, and only root can write it. Use the AUR package, or --deb on Debian and Ubuntu." ;;
    upkeep) say "upkeep works with the package manager. Use the AUR package, or --deb on Debian and Ubuntu." ;;
    soroi-setup | setup) say "soroi-setup comes as a package. Use the AUR package, or --deb on Debian and Ubuntu." ;;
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
    soroi-mcp) say "ffmpeg for the video tools" ;;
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

# The released version of an app, from versions.json. Empty for an app with no release yet.
version_of() {
  sed -n "s/^ *\"$1\": *\"\([0-9][0-9.]*\)\".*/\1/p" "$tmp/versions.json"
}

install_app() {
  app="$1"
  version=$(version_of "$app")
  if [ -z "$version" ]; then fail "$app has no release yet. Build it from source: $SITE"; fi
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
  # PDF loads PDFium from ../lib/<app>, and Secrets finds its browser extension in ../share/<app>.
  if [ -d "$from/lib" ]; then
    mkdir -p "$HOME/.local/lib/$app"
    cp -R "$from/lib/." "$HOME/.local/lib/$app/"
  fi
  if [ -d "$from/extension" ]; then
    mkdir -p "$HOME/.local/share/$app/extension"
    cp -R "$from/extension/." "$HOME/.local/share/$app/extension/"
  fi
  say "Installed $bin/$app"
  needs=$(also_needs "$app")
  if [ -n "$needs" ]; then say "  $app also needs $needs."; fi
}

# Adds the Soroi apt repository once: its key and a source file. apt checks every package
# against the key, and `apt upgrade` updates the apps with the rest of the system.
add_repo() {
  if [ -f "$KEYRING" ] && [ -f "$SOURCES" ]; then return 0; fi
  say "Adding the Soroi apt repository"
  curl -fsSL --proto '=https' -o "$tmp/soroi.gpg" "$APT_REPO/soroi.gpg" || fail "could not download the repository key."
  curl -fsSL --proto '=https' -o "$tmp/soroi.sources" "$APT_REPO/soroi.sources" || fail "could not download the repository source file."
  $sudo install -Dm644 "$tmp/soroi.gpg" "$KEYRING"
  $sudo install -Dm644 "$tmp/soroi.sources" "$SOURCES"
}

main() {
  if [ "${1:-}" = --deb ]; then
    deb=1
    shift
  fi
  if [ "$#" -eq 0 ]; then
    say "Usage: curl -fsSL $SITE/install.sh | sh -s -- <app> ..."
    say "       curl -fsSL $SITE/install.sh | sh -s -- --deb <app> ...   (Debian and Ubuntu)"
    say "Apps: $APPS"
    say "With --deb also: latch standby upkeep soroi-setup"
    exit 1
  fi
  if [ "$deb" = 0 ] && [ "$(id -u)" -eq 0 ]; then fail "run it as your own user, not as root."; fi
  if [ "$(uname -s)" != Linux ]; then fail "this script is for Linux. For macOS see $SITE"; fi
  if [ "$(uname -m)" != x86_64 ]; then fail "the releases are for x86_64, and this computer is $(uname -m). Build from source: $SITE"; fi
  if [ "$deb" = 1 ]; then
    command -v apt-get >/dev/null 2>&1 && command -v dpkg >/dev/null 2>&1 || fail "--deb needs apt and dpkg, as on Debian and Ubuntu."
    sudo=""
    if [ "$(id -u)" -ne 0 ]; then
      command -v sudo >/dev/null 2>&1 || fail "sudo is not installed. Run it as root instead."
      sudo=sudo
    fi
  fi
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
    # The website calls these by their short names. Their packages and binaries keep the soroi- prefix.
    case "$app" in dispatch | docs | mcp | notes | pdf | photos | secrets | sheets | time) app="soroi-$app" ;; esac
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
    # An app with no release yet goes to the list at the end, so the other apps still install.
    released=""
    for app in $wanted_apps; do
      if [ -n "$(version_of "$app")" ]; then
        released="$released $app"
      else
        refused="$refused
  $app has no release yet. Build it from source: $SITE"
      fi
    done
    wanted_apps="$released"
  fi

  if [ -n "$wanted_apps" ] && [ "$deb" = 1 ]; then
    add_repo
    pkgs=""
    for app in $wanted_apps; do pkgs="$pkgs soroi-${app#soroi-}"; done
    $sudo apt-get update </dev/null || fail "apt-get update failed."
    say "Installing$pkgs with apt"
    # shellcheck disable=SC2086
    $sudo apt-get install -y $pkgs </dev/null || fail "apt-get could not install the packages."
  elif [ -n "$wanted_apps" ]; then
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
