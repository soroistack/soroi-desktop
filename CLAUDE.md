# Claude rules for soroi-desktop

## Commits and pushes

- Commit only your own files: `git add <paths>` and `git commit -m "<msg>" -- <paths>`. Other sessions may work in the same checkout and stage their own files.
- Before you push, run `git pull --rebase`. Never force-push.
- A push to `main` runs nothing on GitHub. `ci.yml` starts by hand only.
- So before you push, run clippy with `-D warnings`, the tests and a `--locked` build for the apps you changed.

## Releases

A release publishes the GitHub release, the AUR packages, the Homebrew formula and the apt repo.

- Release with `scripts/release.sh` (it creates and pushes the `<app>-vX.Y.Z` tag, which starts `release.yml`). Do not push to the AUR or the Homebrew tap by hand.
- Before a release, run clippy with `-D warnings`, the tests and a `--locked` build for that app.
- After a release, check that `release.yml` passed and the packages are up.

## Site

The server must not build `site/`: it has too little memory for that. GitHub builds the image.

1. Run `gh workflow run site.yml` on `main` and wait until it passes. It sends the image to Soroi Deploy.
2. Deploy the app `soroi-desktop` in Soroi Deploy. Without step 1 it runs the old image again.
