# Claude rules for soroi-desktop

## Commits and pushes

You may commit and push to `origin` without asking first. This rule replaces "ask before every commit and push" for this repo.

- Commit only your own files: `git add <paths>` and `git commit -m "<msg>" -- <paths>`. Other sessions work in the same checkout and stage their own files.
- Before you push, run `git pull --rebase`. Never force-push.
- A push to `main` runs nothing on GitHub. `ci.yml` starts by hand only, and only when the owner asks.
- So before you push, run clippy with `-D warnings`, the tests and a `--locked` build for the apps you changed.

## Releases

You may release without asking first. A release publishes the GitHub release, the AUR packages, the Homebrew formula and the apt repo.

- Release with `scripts/release.sh` (it creates and pushes the `<app>-vX.Y.Z` tag, which starts `release.yml`). Do not push to the AUR or the Homebrew tap by hand.
- Before a release, run clippy with `-D warnings`, the tests and a `--locked` build for that app.
- After a release, check that `release.yml` passed and the packages are up.
