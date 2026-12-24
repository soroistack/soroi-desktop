# Upkeep

An update and package manager for Arch Linux (pacman and the AUR), Debian 12+ and Ubuntu 24.04+
(apt). Before you run `pacman -Syu`, it shows what the upgrade changes and which parts need you: a
news post to read, a question pacman will ask, an AUR package to rebuild, a restart after. A second
page searches the repos and the AUR, and installs and removes packages. In the style of
[Lookout](../lookout). On Debian and Ubuntu it does the same with apt, see
[Debian and Ubuntu](#debian-and-ubuntu).

![Upkeep overview](docs/overview.png)

- **What changes**: every package with its old and new version, the changed part highlighted,
  and the kind of change: major, minor, patch, rebuild, epoch or new. Packages from the repos and
  from the AUR, with the download size and the change on disk.
- **What needs you**: each package gets notes, and the side panel collects them:
  - **Needs attention**, before or during the upgrade:
    - an Arch news post about a package in the upgrade, also an old post when the upgrade crosses
      its version (`mkinitcpio >= 42`)
    - a library that drops a shared library AUR packages link to, with no other package that
      still provides it
    - a Python, Perl or Ruby update that moves the module folder
    - a package that replaces an installed one
    - a dependency conflict
    - too little disk space
  - **Check after**, once the upgrade is done:
    - a new kernel or core library, so restart
    - graphics drivers or the compositor, so log out
    - config files you changed, so a `.pacnew` can come
    - GRUB and Limine, which pacman does not write to the boot partition
    - orphaned AUR packages
    - unread news
    - a long gap since the last upgrade
- **Safe to check**: the check syncs a temporary copy of the package databases, like
  `checkupdates`. The system database stays as it is, so a check never causes a partial upgrade.
- **Upgrade in the window**: the Upgrade button runs the upgrade in Upkeep, without a terminal.
  When pacman needs root, Upkeep asks for your password in its own dialog and keeps it only until
  the job ends, so yay, makepkg and pacman ask once. A progress view shows one bar split into the
  stages (prepare, download, build, check, install, finish), one tile per package, the packages with
  their old and new version as they install, and the raw output on request. Hide it to keep using
  the window. The result of an upgrade stays until you close it, and a failure shows the whole output.
- **How the password works**: jobs run with Upkeep's own `sudo` first on `PATH`. It runs the real
  `sudo -A`, and sudo asks `upkeep --askpass`, which gets the password from the window over a
  socket in `$XDG_RUNTIME_DIR`. The socket answers only processes of the running job. Without
  sudo, `pkexec` and your desktop's polkit agent ask instead.
- **No questions**: pacman takes the default answer to every question (`--noconfirm`); yay and
  paru build as you and skip their review menus. On Debian and Ubuntu, apt keeps your changed
  config files. **Use terminal** in the dialog runs the job in a terminal instead, so you can
  answer the questions yourself.
- **Update one package**: select a package and press Update (Ctrl Shift U) to update only that
  one, on the Updates page or for an outdated package on the Packages page. Repo packages run
  `sudo pacman -Sy --needed repo/name`, AUR packages `yay -S --aur --needed name` (paru, or
  `makepkg -si`), apt `apt install --only-upgrade name`. On Arch the dialog warns that a partial
  upgrade is not supported, so run the full upgrade soon after.
- **Find, install and remove**: Upkeep opens on the Packages page with the cursor in the search. Repo
  matches show with each key, and AUR matches follow. The update check runs in the background at low
  priority, so it never slows a search. The page also lists the installed packages. Select a package for its details: dependencies,
  what requires it, and for the AUR the maintainer, votes and the PKGBUILD. Install runs
  `sudo pacman -S repo/name`, or `yay -S --aur name` (paru, or `makepkg -si` without a helper).
  Remove runs `sudo pacman -Rs name`. Both run in the window like the upgrade, after a dialog
  that warns about packages the system needs, packages other packages require, orphaned or
  out-of-date AUR packages, and pending updates.
- **Themes**: the same palettes as Lookout. *System*, the default, follows your GTK theme.

## Install

```
yay -S soroi-upkeep-bin    # prebuilt
yay -S soroi-upkeep        # builds from source
```

From source (Rust 1.88 or newer), in the repository root:

```
scripts/install.sh upkeep
```

It needs `pacman-contrib` for `checkupdates`, and `curl` for the AUR and the news feed.

## Debian and Ubuntu

Upkeep uses apt when pacman is not installed. There is no AUR and no news feed there, so those
parts do not show.

- **Safe to check**: the check runs `apt-get update` into `~/.cache/upkeep/apt`, as your user, and
  plans the upgrade with `apt-get -s dist-upgrade`. The system lists stay as they are. If the
  refresh fails, the check reads the system lists and says that they can be old.
- **What needs you**: packages the upgrade removes, held packages (`apt-mark hold`), upgrades apt
  keeps back, config files you changed (dpkg asks which version to keep), a new kernel, libc or
  systemd (restart), a restart an earlier upgrade asked for, leftover `.dpkg-dist` and `.dpkg-old`
  files, and on Ubuntu, phased updates that wait for this machine's turn.
- **Upgrade, install, remove** run in the window with `apt-get update && apt-get full-upgrade`,
  `apt-get install name` and `apt-get remove --autoremove name`. Upkeep asks for the sudo
  password. Without sudo, pkexec asks. **Use terminal** runs them with `sudo apt` or `su -c`.

## Use

Run `upkeep`, or open it from your app launcher. Run `upkeep --check` for the same check as text.
Its exit code is 3 when something needs attention, so scripts and status bars can use it.

| Key                   | Action                                 |
| --------------------- | -------------------------------------- |
| `F5` or `Ctrl R`      | Check again                            |
| `Ctrl U`              | Upgrade                                |
| `Ctrl 1`, `Ctrl 2`    | Updates page, Packages page            |
| `/` or `Ctrl F`       | Filter, or search on the Packages page |
| `Tab`                 | Next list: all, attention, caution, AUR, new. On Packages: all, repos, AUR, installed |
| `↑` `↓` `PgUp` `PgDn` | Select a package                       |
| `Enter`               | Open the selected package's page       |
| `Ctrl I`              | Install the selected package (Packages) |
| `Del`                 | Remove the selected package (Packages) |
| `Esc`                 | Clear the filter, then the selection   |

![A package and its notes, in Rosé Pine Dawn](docs/package.png)

![The upgrade confirm](docs/confirm.png)

## Develop

```
cargo run                 # this machine
cargo run -- --demo       # a made-up upgrade, for screenshots
cargo run -- --query firefox
cargo run -- --update firefox   # asks to update one package on the updates page (Beacon's "update <app>")
cargo run -- --check      # the check as text
cargo test
```

`scripts/shot.sh <out.png> [args]` takes a screenshot on a hidden Hyprland output.

## License

MIT
