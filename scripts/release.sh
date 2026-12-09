#!/usr/bin/env bash
# Publishes a new version of one app: bumps it in apps/<app>/Cargo.toml, commits, tags and pushes.
# The tag <app>-v<version> starts .github/workflows/release.yml, which builds the app, makes the
# GitHub release and updates the AUR and Homebrew packages the app has.
# Usage: scripts/release.sh lookout 0.2.2
set -euo pipefail
cd "$(dirname "$0")/.."

app="${1:?usage: scripts/release.sh <app> <version>, for example lookout 0.2.2}"
v="${2:?usage: scripts/release.sh <app> <version>, for example lookout 0.2.2}"
manifest="apps/$app/Cargo.toml"
tag="$app-v$v"
[ -f "$manifest" ] || { echo "No app named $app in apps/." >&2; exit 1; }
[[ "$v" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "The version must look like 0.2.0." >&2; exit 1; }
[ "$(git branch --show-current)" = main ] || { echo "Release from the main branch." >&2; exit 1; }
[ -z "$(git status --porcelain)" ] || { echo "Commit or stash your changes first." >&2; exit 1; }
if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
  echo "Tag $tag exists already." >&2
  exit 1
fi

git pull --ff-only
sed -i.bak "/^\[package\]/,/^\[/ s/^version = \".*\"/version = \"$v\"/" "$manifest"
rm "$manifest.bak"
# Writes the new version into Cargo.lock, without network access.
cargo update --workspace --offline
# The website shows the versions and which apps have a .deb. It changes there with its next deploy.
scripts/site-versions.sh "$app"
# The app pages list the changes of each release, from the feat and fix commits since the last tag.
node site/scripts/changelog.ts "$app" "$v"

# A first release can already have this version. Then there is nothing to commit.
git diff --quiet || git commit -am "chore: release $tag"
git tag "$tag"
git push origin main "$tag"
echo "Pushed $tag. Follow the release with: gh run watch"
