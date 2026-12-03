#!/usr/bin/env bash
# Writes the released version of every app, and the apps whose release has a .deb or a Homebrew
# formula, for the website. release.sh runs it for the app it releases.
# Usage: scripts/site-versions.sh <app>
set -euo pipefail
cd "$(dirname "$0")/.."
app="${1:?usage: scripts/site-versions.sh <app>, the app that is being released}"
[ -f "apps/$app/Cargo.toml" ] || { echo "No app named $app in apps/." >&2; exit 1; }

versions=site/src/features/landing/versions.json
debs=site/src/features/landing/debs.json
brews=site/src/features/landing/brews.json
touch "$versions" "$debs" "$brews"
old_versions=$(cat "$versions")
old_debs=$(cat "$debs")
old_brews=$(cat "$brews")

# Only the app being released changes. An app with packaging but no release yet stays out, so the
# site never offers a download that does not exist.
{
  echo "{"
  first=1
  for manifest in apps/*/Cargo.toml; do
    dir=$(dirname "$manifest")
    name=$(basename "$dir")
    if [ "$name" = "$app" ]; then
      version=$(sed -n '/^\[package\]/,/^\[/ s/^version = "\(.*\)"/\1/p' "$manifest")
    else
      version=$(sed -n "s/^ *\"$name\": *\"\([0-9.]*\)\".*/\1/p" <<<"$old_versions")
    fi
    [ -n "$version" ] || continue
    [ "$first" = 1 ] || echo ","
    first=0
    printf '  "%s": "%s"' "$name" "$version"
  done
  printf '\n}\n'
} >"$versions"

# release.yml builds a .deb for every app with packaging/deb/control.
{
  echo "["
  first=1
  for manifest in apps/*/Cargo.toml; do
    dir=$(dirname "$manifest")
    name=$(basename "$dir")
    if [ "$name" = "$app" ]; then
      [ -f "$dir/packaging/deb/control" ] || continue
    else
      grep -q "^ *\"$name\",\?$" <<<"$old_debs" || continue
    fi
    [ "$first" = 1 ] || echo ","
    first=0
    printf '  "%s"' "$name"
  done
  printf '\n]\n'
} >"$debs"

# release.yml writes a Homebrew formula for every app with packaging/homebrew/<app>.rb.tmpl.
{
  echo "["
  first=1
  for manifest in apps/*/Cargo.toml; do
    dir=$(dirname "$manifest")
    name=$(basename "$dir")
    if [ "$name" = "$app" ]; then
      [ -f "$dir/packaging/homebrew/$name.rb.tmpl" ] || continue
    else
      grep -q "^ *\"$name\",\?$" <<<"$old_brews" || continue
    fi
    [ "$first" = 1 ] || echo ","
    first=0
    printf '  "%s"' "$name"
  done
  printf '\n]\n'
} >"$brews"
