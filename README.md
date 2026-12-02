# Soroi Desktop

Small, fast desktop apps for Linux, from [Soroi](https://soroi.dev). Each app does one job,
opens at once and follows your GTK theme, or uses one of the shared palettes: Rosé Pine (main,
moon, dawn), Catppuccin Mocha and Latte, Tokyo Night, Gruvbox Dark, Nord and Dracula.

No app needs an account. Apps that hold your data, like the calendar, work with local files and
other services on their own. Sign in with Soroi to sync them with your Soroi workspace.

| App                             | What it does                                                      |
| ------------------------------- | ----------------------------------------------------------------- |
| [Lookout](apps/lookout)         | System monitor: CPU, memory, disks, network and processes         |
| [Uplink](apps/uplink)           | Network manager: Wi-Fi, wired and VPN on one screen               |
| [Earshot](apps/earshot)         | Volume control for PipeWire and PulseAudio                        |
| [Dayglass](apps/dayglass)       | Calendar popover for waybar: your own events, Google and iCal     |
| [Upkeep](apps/upkeep)           | Shows what an upgrade changes before you run it: pacman, AUR, apt |
| [Headroom](apps/headroom)       | Shows what fills your disks, as a sunburst like Filelight         |
| [Beacon](apps/beacon)           | Keyboard launcher: apps, calculator, system commands and Claude   |
| [Backdrop](apps/backdrop)       | Wallpaper sets that change with the time of day                   |
| [Burrow](apps/burrow)           | File browser: previews, drives, trash with undo, keyboard first   |
| [Pinhole](apps/pinhole)         | Image viewer: zoom, filmstrip, photo details and slideshows       |
| [Latch](apps/latch)             | Lock screen: blurred wallpaper, clock and a quote of the day      |
| [Manifest](apps/manifest)       | Device manager: every device, its driver and its live state       |
| [Tidings](apps/tidings)         | Notifications: popups, history, do not disturb, app rules         |
| [Lineup](apps/lineup)           | Display manager for Hyprland: arrange screens, modes and scale    |
| [Tailor](apps/tailor)           | Settings: themes, fonts, cursor, keyboard, touchpad, night light  |
| [Moorings](apps/moorings)       | Dev servers: what runs on which port, from which worktree         |
| [Skyline](apps/skyline)         | Status bar for Hyprland: workspaces, tray, network, sound, power  |
| [Standby](apps/standby)         | Power and idle: profiles, charge limit, idle timers and lid       |
| [Viewfinder](apps/viewfinder)   | Screenshots and recordings: select an area, mark it up or trim it |
| [Notes](apps/soroi-notes)       | Notes on this computer: pages, page links and images, Soroi sync  |
| [soroi-setup](apps/soroi-setup) | First-run setup: apps, desktop shortcuts and autostart, a theme   |

Lookout and Dayglass also run on macOS, where Dayglass lives in the menu bar. Notes is the
next app for macOS. The other apps are Linux tools. They come as packages for Arch, Debian 12
and 13, and Ubuntu 24.04 and newer.

## Install

Arch:

```
yay -S soroi-lookout-bin    # every app: soroi-<app>-bin, Notes is soroi-notes-bin
```

Debian 12 and 13, Ubuntu 24.04 and newer (x86_64): add the signed Soroi apt repository once.
Then apt installs the apps with their dependencies, and `sudo apt upgrade` updates them.

```
curl -fsSL https://soroistack.github.io/soroi-desktop/soroi.gpg | \
  sudo tee /usr/share/keyrings/soroi-archive-keyring.gpg >/dev/null
curl -fsSL https://soroistack.github.io/soroi-desktop/soroi.sources | \
  sudo tee /etc/apt/sources.list.d/soroi.sources >/dev/null
sudo apt update
sudo apt install soroi-lookout soroi-beacon    # every app: soroi-<app>
```

`curl -fsSL https://desktop.soroi.dev/install.sh | sh -s -- --deb lookout beacon` does the same
in one line. Each GitHub release also has the `.deb` file.

Or set up the whole desktop at once. `soroi-setup` installs the apps you pick, adds their
autostart and shortcuts to your desktop (Hyprland, Sway, i3, niri, GNOME, KDE and others),
and sets one theme in all of them:

```
yay -S soroi-setup-bin && soroi-setup                                                  # Arch
curl -fsSL https://desktop.soroi.dev/install.sh | sh -s -- --deb soroi-setup && soroi-setup  # Debian, Ubuntu
```

Homebrew, for Lookout and Dayglass on macOS:

```
brew tap soroistack/soroi-desktop https://github.com/soroistack/soroi-desktop
brew install lookout dayglass
```

From source (Rust 1.88 or newer):

```
git clone https://github.com/soroistack/soroi-desktop
cd soroi-desktop
scripts/install.sh uplink      # binary in ~/.local/bin, desktop file and icons
```

## Layout

```
apps/<app>/        one app: its code, assets, README and AUR/Debian/Homebrew packaging
crates/keys/       soroi-desktop-keys: key combos and the binds in a Hyprland Lua config
crates/theme/      soroi-desktop-theme: palettes, fonts, motion and the GTK theme lookup
scripts/           install, release and packaging scripts for every app
site/              the Soroi Desktop landing page (TanStack Start, pre-rendered)
```

Each app keeps its own widgets in `src/theme/parts.rs`. Everything in `crates/theme` is shared,
so a palette or font change reaches every app.

## Develop

```
cargo build                    # every app
cargo run -p earshot -- --demo # one app, with made-up data
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Earshot needs libpulse to build. Releases are per app: see [RELEASING.md](RELEASING.md).

The landing page is in `site/`: `pnpm install && pnpm dev` there serves it on port 3121.

## License

MIT
