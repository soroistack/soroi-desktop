# Upkeep

An update manager for Arch Linux, for pacman and the AUR. Before you run `pacman -Syu`, it shows
what the upgrade changes and which parts need you: a news post to read, a question pacman will
ask, an AUR package to rebuild, a restart after. One screen, in the style of
[Lookout](../lookout).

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
- **Upgrade in a terminal**: the Upgrade button opens your terminal with `yay -Syu`
  (or `paru -Syu`, or `sudo pacman -Syu`). Pacman asks its questions there, and Upkeep checks
  again when the window closes.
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

## Use

Run `upkeep`, or open it from your app launcher. Run `upkeep --check` for the same check as text.
Its exit code is 3 when something needs attention, so scripts and status bars can use it.

| Key                   | Action                                 |
| --------------------- | -------------------------------------- |
| `F5` or `Ctrl R`      | Check again                            |
| `Ctrl U`              | Upgrade                                |
| `/` or `Ctrl F`       | Filter                                 |
| `Tab`                 | Next list: all, attention, caution, AUR, new |
| `↑` `↓` `PgUp` `PgDn` | Select a package                       |
| `Enter`               | Open the selected package's page       |
| `Esc`                 | Clear the filter, then the selection   |

![A package and its notes, in Rosé Pine Dawn](docs/package.png)

![The upgrade confirm](docs/confirm.png)

## Develop

```
cargo run                 # this machine
cargo run -- --demo       # a made-up upgrade, for screenshots
cargo run -- --check      # the check as text
cargo test
```

`scripts/shot.sh <out.png> [args]` takes a screenshot on a hidden Hyprland output.

## License

MIT
