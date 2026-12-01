#!/usr/bin/env bash
# Writes the version of every released app for the website. release.sh runs it.
# Usage: scripts/site-versions.sh
set -euo pipefail
cd "$(dirname "$0")/.."

out=site/src/features/landing/versions.json
{
  echo "{"
  first=1
  for manifest in apps/*/Cargo.toml; do
    dir=$(dirname "$manifest")
    # An app without a package has no release.
    [ -d "$dir/packaging" ] || continue
    version=$(sed -n '/^\[package\]/,/^\[/ s/^version = "\(.*\)"/\1/p' "$manifest")
    [ "$first" = 1 ] || echo ","
    first=0
    printf '  "%s": "%s"' "$(basename "$dir")" "$version"
  done
  printf '\n}\n'
} >"$out"
