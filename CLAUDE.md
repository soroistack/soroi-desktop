# Claude rules for soroi-desktop

## Commits and pushes

You may commit and push to `origin` without asking first. This rule replaces "ask before every commit and push" for this repo.

- Commit only your own files: `git add <paths>` and `git commit -m "<msg>" -- <paths>`. Other sessions work in the same checkout and stage their own files.
- Before you push, run `git pull --rebase`. Never force-push.
- A push to `main` runs nothing on GitHub. `ci.yml` starts by hand only, and only when the owner asks.
- So before you push, run clippy with `-D warnings`, the tests and a `--locked` build for the apps you changed.

## No releases

Do not release. A release is production here: it publishes the GitHub release, the AUR packages and the Homebrew formula.

- Do not run `scripts/release.sh`.
- Do not create or push tags (`<app>-vX.Y.Z` starts `release.yml`).
- Do not push to the AUR or the Homebrew tap by hand.

Ask the owner before any release.
