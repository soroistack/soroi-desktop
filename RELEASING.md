# Releasing

Each app has its own version and its own releases. A release is one command, from the
repository root:

```
scripts/release.sh lookout 0.2.2
```

It bumps the version in `apps/lookout/Cargo.toml`, writes the release's `feat` and `fix` commits to
`site/src/features/landing/changelog.json` (the app page and the GitHub release show them), commits `chore: release lookout-v0.2.2`,
tags `lookout-v0.2.2` and pushes. CI skips that commit; the release workflow tests it instead.
The tag starts `.github/workflows/release.yml`, which checks that the tag names an app in
`apps/` and matches its `Cargo.toml`, and then runs two independent tracks:

- **Linux** (a few minutes): run the app's tests, build Linux x86_64 in a Debian 12 container,
  create the GitHub release with the Linux archive and the `.deb`, push the app's two AUR
  packages with fresh checksums and `.SRCINFO` (one builds from source, the `-bin` one uses the
  prebuilt archive), and commit the PKGBUILDs to `main`.

  Debian 12 has glibc 2.36, the oldest one we support. So the binary runs on Debian 12 and 13,
  Ubuntu 24.04 and newer, and every newer distribution. `scripts/package-deb.sh` builds the
  `.deb` from the same files as the archive: the dependencies of the linked libraries come
  from `dpkg-shlibdeps`, the rest from `apps/<app>/packaging/deb/control`. Posts, Rove and
  Twofold have no `.deb`, because they need the `cef` package of Arch.
- **macOS**, for apps with `packaging/homebrew/<app>.rb.tmpl` (every app but Posts, Rove and Twofold): build
  Apple silicon and Intel in one job, add both archives to the same release, write
  `Formula/<app>.rb` and commit it to `main`.

Free macOS runners can queue for a long time. The Linux track never waits for them, so
Arch users get the release first.

Follow it with `gh run watch`. Everything lives in this repo: the repo is its own Homebrew
tap, and the AUR packages are pushed from here.

## Package names

Debian and Ubuntu: `soroi-<app>` (`soroi-setup` for Soroi Setup), one `.deb` per release,
named `soroi-<app>_<version>-1_amd64.deb`. Apps whose folder already starts with `soroi-` keep
one prefix: `soroi-setup`, `soroi-notes`.

| App         | AUR                                        | Homebrew      |
| ----------- | ------------------------------------------ | ------------- |
| Lookout     | `soroi-lookout`, `soroi-lookout-bin`       | `lookout`     |
| Uplink      | `soroi-uplink`, `soroi-uplink-bin`         | `uplink`      |
| Earshot     | `soroi-earshot`, `soroi-earshot-bin`       | `earshot`     |
| Dayglass    | `soroi-dayglass`, `soroi-dayglass-bin`     | `dayglass`    |
| Upkeep      | `soroi-upkeep`, `soroi-upkeep-bin`         | `upkeep`      |
| Headroom    | `soroi-headroom`, `soroi-headroom-bin`     | `headroom`    |
| Beacon      | `soroi-beacon`, `soroi-beacon-bin`         | `beacon`      |
| Manifest    | `soroi-manifest`, `soroi-manifest-bin`     | `manifest`    |
| Latch       | `soroi-latch`, `soroi-latch-bin`           | `latch`       |
| Viewfinder  | `soroi-viewfinder`, `soroi-viewfinder-bin` | `viewfinder`  |
| Tether      | `soroi-tether`, `soroi-tether-bin`         | `tether`      |
| Burrow      | `soroi-burrow`, `soroi-burrow-bin`         | `burrow`      |
| Pinhole     | `soroi-pinhole`, `soroi-pinhole-bin`       | `pinhole`     |
| Matinee     | `soroi-matinee`, `soroi-matinee-bin`       | `matinee`     |
| Lineup      | `soroi-lineup`, `soroi-lineup-bin`         | `lineup`      |
| Tailor      | `soroi-tailor`, `soroi-tailor-bin`         | `tailor`      |
| Standby     | `soroi-standby`, `soroi-standby-bin`       | `standby`     |
| Backdrop    | `soroi-backdrop`, `soroi-backdrop-bin`     | `backdrop`    |
| Moorings    | `soroi-moorings`, `soroi-moorings-bin`     | `moorings`    |
| Jukebox     | `soroi-jukebox`, `soroi-jukebox-bin`       | `jukebox`     |
| Bough       | `soroi-bough`, `soroi-bough-bin`           | `bough`       |
| Nib         | `soroi-nib`, `soroi-nib-bin`               | `nib`         |
| Roundtrip   | `soroi-roundtrip`, `soroi-roundtrip-bin`   | `roundtrip`   |
| Gangway     | `soroi-gangway`, `soroi-gangway-bin`       | `gangway`     |
| Rove        | `soroi-rove`, `soroi-rove-bin`             | none          |
| Swarm       | `soroi-swarm`, `soroi-swarm-bin`           | `swarm`       |
| Mailroom    | `soroi-mailroom`, `soroi-mailroom-bin`     | `mailroom`    |
| Skyline     | `soroi-skyline`, `soroi-skyline-bin`       | `skyline`     |
| Tidings     | `soroi-tidings`, `soroi-tidings-bin`       | `tidings`     |
| Soroi Setup | `soroi-setup`, `soroi-setup-bin`           | `soroi-setup` |
| Notes       | `soroi-notes`, `soroi-notes-bin`           | `soroi-notes` |
| Chat        | `soroi-chat`, `soroi-chat-bin`             | `soroi-chat`  |
| Posts       | `soroi-posts`, `soroi-posts-bin`           | none          |
| Dispatch    | `soroi-dispatch`, `soroi-dispatch-bin`     | `soroi-dispatch` |
| Soroi MCP   | `soroi-mcp`, `soroi-mcp-bin`               | `soroi-mcp`   |

Homebrew formulae keep the binary names, because they live in this repo's tap. Where
homebrew-core has the same name, users install with the full name, for example
`brew install soroistack/soroi-desktop/latch`. soroi-setup always uses the full name.

Every app uses the `soroi-` prefix, like the other Soroi packages. It also avoids clashes:
`uplink`, `beacon` and `earshot-bin` are other people's packages on the AUR. The binaries
keep the short names.

## One-time setup

The apt repository needs GitHub Pages with the source "GitHub Actions", and the signing key:

```
gh api -X POST repos/soroistack/soroi-desktop/pages -f build_type=workflow
gh secret set APT_SIGNING_KEY --repo soroistack/soroi-desktop < apt-signing-key.asc
gh workflow run apt.yml --repo soroistack/soroi-desktop
```

Keep a copy of `apt-signing-key.asc` in the password manager. GitHub never shows a secret again.

The AUR step needs an SSH key that may push to the AUR. Use a key just for this, not your
personal key, so the workflow can do nothing else with it:

```
ssh-keygen -t ed25519 -N "" -C "soroi-desktop-release@github-actions" -f /tmp/soroi-desktop-aur
gh secret set AUR_SSH_PRIVATE_KEY --repo soroistack/soroi-desktop < /tmp/soroi-desktop-aur
cat /tmp/soroi-desktop-aur.pub
rm /tmp/soroi-desktop-aur /tmp/soroi-desktop-aur.pub
```

Paste the printed public key into <https://aur.archlinux.org> under My Account, SSH Public
Key (one key per line, next to your own), and save.

The first push of each name creates that package on the AUR under your account.

## How users install

- Arch: `yay -S soroi-<app>-bin` (prebuilt, fast), or the name
  without `-bin` (builds from the release source).
- Debian and Ubuntu: the apt repository at <https://apt.soroi.dev>.
  `install.sh --deb <app> ...` and `soroi-setup` add it (the key goes to
  `/usr/share/keyrings/soroi-archive-keyring.gpg`, the source to
  `/etc/apt/sources.list.d/soroi.sources`) and install with apt. `sudo apt upgrade` updates the
  apps from then on.
- macOS and Linux with Homebrew:

  ```
  brew tap soroistack/soroi-desktop https://github.com/soroistack/soroi-desktop
  brew install lookout
  ```

  The formula uses the prebuilt archives from the GitHub release, so there is no Rust
  build on the user's machine. `brew upgrade` picks up new releases.
- Anyone: download an archive from the GitHub release page, or run
  `scripts/install.sh <app>` in a clone.

## The apt repository

`apt.yml` publishes the repository on GitHub Pages, at <https://apt.soroi.dev> (a CNAME to
`soroistack.github.io` at the soroi.dev DNS host). The first address,
<https://soroistack.github.io/soroi-desktop>, redirects there, so source files that still name it
keep working. It runs after every successful `release`
and `deb` run, and by hand with `gh workflow run apt.yml`. It downloads the current `.deb` of
every app in `debs.json` from its GitHub release, writes the indexes with `apt-ftparchive` and
signs `InRelease` and `Release.gpg`. Only the current version of each app is in it.

The signing key's public half is `packaging/apt/soroi.gpg` (fingerprint
`ED3C E8BC 495C 79DA BFCA 7E1A CC1D 3F60 D34A A3D4`). Users trust that file, so the workflow
signs only with the matching private key, from the `APT_SIGNING_KEY` secret. A new key locks out
every user who added the old one: they must download `soroi.gpg` again.

## Releases from before the .deb packages

Releases made before `release.yml` built a `.deb` have none. `deb.yml` adds one to existing
releases. It starts by hand only:

```
gh workflow run deb.yml                                       # the current release of every app
gh workflow run deb.yml -f tags="lookout-v0.3.0 burrow-v0.1.0"
```

It builds each tag's own source in Debian 12 with the packaging files from `main`, and adds the
`.deb` to that release. The archives and the AUR packages stay as they are.

## The website

`scripts/release.sh` runs `scripts/site-versions.sh <app>`, which writes three files the site reads:

- `site/src/features/landing/versions.json`: the released version of each app. Only the app
  being released changes. An app with packaging but no release yet stays out of it, so the
  site and install.sh never offer a download that does not exist.
- `site/src/features/landing/debs.json`: the apps whose current release has a `.deb`. The
  Debian and Ubuntu tab of the install box shows only these. An app gets in when it is released
  with `packaging/deb/control`.
- `site/src/features/landing/brews.json`: the apps whose current release has a Homebrew formula.
  The macOS tab of the install box shows only these. An app gets in when it is released with
  `packaging/homebrew/<app>.rb.tmpl`.

## If a step fails

- Tag and Cargo.toml differ: delete the tag (`git push --delete origin lookout-v0.2.2` and
  `git tag -d lookout-v0.2.2`), fix the version, run the script again.
- A build or test fails: fix it on `main`, then delete and push the tag again. Nothing is
  published before the Linux build and tests pass.
- The macOS job is cancelled or fails: re-run only that job (and `homebrew` after it)
  from the Actions page. The Linux release and the AUR packages are already out.
- The AUR step fails (key, network): re-run the `aur` job from the Actions page.

## The Lookout website

`apps/lookout/site/` is the website at <https://lookout.kaarel.dev>. It is a TanStack Start
app that renders every page to static HTML at build time (`pnpm build` writes
`site/dist/client`). Dokkr builds `site/Dockerfile` with `apps/lookout/site/` as the root and
redeploys on every push to `main`.

## Later

- A double-clickable macOS app (a cask with `Lookout.app`) needs an app bundle, and it
  opens without a warning only when it is signed and notarized with an Apple Developer
  account (99 USD a year). Until then Mac users start `lookout` from a terminal.
- homebrew-core (plain `brew install lookout` without the tap) needs a project with some
  traction; apply when it has users.
