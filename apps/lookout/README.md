# Lookout

A fast, good-looking system monitor for Linux and macOS. It does what htop does, in a window:
CPU per core, memory, swap and load at a glance, and a process list you can filter, sort, view as a
tree, and stop. All on one screen.

![Lookout process list](site/src/assets/screenshots/processes.png)

- **Processes**: sort by any column, filter by name, command, folder, user or PID, and press Tab
  for the tree view. Each of your processes shows the folder it runs in, so a stray dev server
  shows its project.
- **Tree by app**: the tree groups processes by app and service, not under systemd or launchd.
  Your groups come first, and each group shows its total CPU and memory.
- **Stop a process**: Terminate (SIGTERM) or Kill (SIGKILL), with a confirm step.
- **At a glance**: a bar per CPU core over three minutes of CPU history, and memory, swap and load
  cards that fill up to their level, with used and total like htop. On battery power the top bar
  also shows the battery level.
- **Themes**: Rosé Pine (main, moon, dawn), Catppuccin Mocha and Latte, Tokyo Night,
  Gruvbox Dark, Nord and Dracula. *System*, the default, follows your desktop: a GTK theme from
  one of these families picks its palette, any other theme picks dark or light.
- **Light on the machine**: written in Rust, samples every 1.5 s and only redraws when
  something changes.

Website: <https://lookout.kaarel.dev>

## Install

**Arch Linux** (AUR):

```
yay -S soroi-lookout-bin    # prebuilt
yay -S soroi-lookout        # builds from source
```

**macOS and Linux** (Homebrew):

```
brew tap soroistack/soroi-desktop https://github.com/soroistack/soroi-desktop
brew install lookout
```

**From source** (Rust 1.88 or newer):

```
cargo install --git https://github.com/soroistack/soroi-desktop lookout
```

Then run `lookout`, or open it from your app launcher.

## Keys

| Key                       | Action                                  |
| ------------------------- | --------------------------------------- |
| `/` or `Ctrl F`           | Filter                                  |
| `↑` `↓` `PgUp` `PgDn`     | Select a process                        |
| `Del` or `F9`             | Terminate the selected process          |
| `Shift Del`               | Kill the selected process               |
| `Tab` or `F5`             | List or tree                            |
| `Space`                   | Pause                                   |
| `Esc`                     | Clear the filter, then the selection    |

On a Mac, `Backspace` works for `Del`.

## Screens

![Tree view in Catppuccin Latte](site/src/assets/screenshots/tree.png)

## Develop

```
cargo run                 # this machine
cargo run -- --demo       # made-up processes, for screenshots
cargo test
```

`scripts/shot.sh <out.png> [args]` takes a screenshot on Hyprland. `scripts/release.sh lookout 0.2.2`
in the repository root publishes a release: GitHub, the AUR and the Homebrew formula update from
CI. See [RELEASING.md](../../RELEASING.md).

The website is in `site/` (TanStack Start, pre-rendered to static HTML).

## License

MIT
