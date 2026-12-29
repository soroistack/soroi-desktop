# Soroi Desktop

Small, fast desktop apps for Linux and macOS, from [Soroi](https://soroi.dev). Each app does one job,
opens at once and follows your GTK theme, or uses one of the shared palettes: Rosé Pine (main,
moon, dawn), Catppuccin Mocha and Latte, Tokyo Night, Gruvbox Dark, Nord and Dracula.

Only Chat and Photos need an account. Apps that hold your data, like the calendar, work with local files and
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
| [Backdrop](apps/backdrop)       | Wallpapers, still or changing with the time of day               |
| [Tether](apps/tether)           | Terminal: GPU, tabs and splits, Kitty protocols and config        |
| [Burrow](apps/burrow)           | File browser: previews, drives, trash with undo, keyboard first   |
| [Pinhole](apps/pinhole)         | Image viewer: zoom, filmstrip, photo details and slideshows       |
| [Matinee](apps/matinee)         | Video player: every format mpv plays, resume, subtitles, MPRIS    |
| [Jukebox](apps/jukebox)         | Player for Spotify: search, playlists, mixes that sort your songs |
| [Latch](apps/latch)             | Lock screen: blurred wallpaper, clock and a quote of the day      |
| [Manifest](apps/manifest)       | Device manager: every device, its driver and its live state       |
| [Tidings](apps/tidings)         | Notifications: popups, history, do not disturb, app rules         |
| [Lineup](apps/lineup)           | Display manager: arrange screens, modes, scale and brightness     |
| [Tailor](apps/tailor)           | Settings: themes, fonts, cursor, keyboard, touchpad, night light  |
| [Nib](apps/nib)                 | Minimal code editor with Vim keys to review what AI agents write  |
| [Twofold](apps/twofold)         | Visual review: pages, pictures and games before and after (Arch)  |
| [Bough](apps/bough)             | Git graph: branches, diffs, staging and the everyday git actions  |
| [Roundtrip](apps/roundtrip)     | API client: endpoints, cases and flows that your AI agent writes  |
| [Moorings](apps/moorings)       | Dev servers: what runs on which port, from which worktree         |
| [Rove](apps/rove)               | Browser: no ads, Chrome extensions, AI apps can use it (Arch)     |
| [Swarm](apps/swarm)             | Torrents: magnet links, search, play videos while they download   |
| [Gangway](apps/gangway)         | SSH hosts: find one, see if it answers, connect                   |
| [Mailroom](apps/mailroom)       | Mail catcher: read the mail local apps send, Mailpit API          |
| [Dispatch](apps/soroi-dispatch) | Claude Code tasks on a kanban board: what each one needs from you |
| [Skyline](apps/skyline)         | Status bar for Hyprland: workspaces, tray, network, sound, power  |
| [Standby](apps/standby)         | Power and idle: profiles, charge limit, idle timers and lid       |
| [Viewfinder](apps/viewfinder)   | Screenshots and recordings: select an area, mark it up or trim it |
| [Notes](apps/soroi-notes)       | Notes on this computer: pages, page links and images, Soroi sync  |
| [Sheets](apps/soroi-sheets)     | Spreadsheets on this computer: tabs, formulas, CSV, Soroi sync    |
| [Docs](apps/soroi-docs)         | Documents on real pages: .docx and PDF in and out, Soroi sync     |
| [PDF](apps/soroi-pdf)           | PDFs: read, mark up, fill in forms, rearrange pages, Soroi sync   |
| [Posts](apps/soroi-posts)       | Social posts and replies: Claude fills in, Enter posts (Linux)    |
| [Time](apps/soroi-time)         | A timer for your hours in the tray or menu bar, Soroi Time sync   |
| [Photos](apps/soroi-photos)     | Backs up photo folders to Soroi Photos from the tray, upload only |
| [Chat](apps/soroi-chat)         | Channels and direct messages of your Soroi workspace, live        |
| [Secrets](apps/soroi-secrets)   | Passwords and API keys, end-to-end encrypted, fill on request     |
| [soroi-setup](apps/soroi-setup) | First-run setup: apps, desktop shortcuts and autostart, a theme   |

Every app but Posts, Rove and Twofold runs on Linux and macOS. On macOS the system tools drive the macOS parts: Core Audio,
CoreGraphics, pmset, networksetup, system_profiler and `defaults`. Dayglass lives in the menu
bar, Skyline is a bar window under it, Tidings keeps the history of Notification Center, and
Latch locks every screen with a kiosk window and the account password. The apps come as packages
for Arch, Debian 12 and 13, and Ubuntu 24.04 and newer, and as Homebrew formulae for macOS.

## Install

Arch:

```
yay -S soroi-lookout-bin    # every app: soroi-<app>-bin, Notes is soroi-notes-bin
```

Debian 12 and 13, Ubuntu 24.04 and newer (x86_64): add the signed Soroi apt repository once.
Then apt installs the apps with their dependencies, and `sudo apt upgrade` updates them.

```
curl -fsSL https://apt.soroi.dev/soroi.gpg | \
  sudo tee /usr/share/keyrings/soroi-archive-keyring.gpg >/dev/null
curl -fsSL https://apt.soroi.dev/soroi.sources | \
  sudo tee /etc/apt/sources.list.d/soroi.sources >/dev/null
sudo apt update
sudo apt install soroi-lookout soroi-beacon    # every app: soroi-<app>
```

`curl -fsSL https://desktop.soroi.dev/install.sh | sh -s -- --deb lookout beacon` does the same
in one line. Each GitHub release also has the `.deb` file.

Or set up the whole desktop at once. `soroi-setup` installs the apps you pick, adds their
autostart and shortcuts to your desktop (Hyprland, Sway, i3, niri, GNOME, KDE and others, or
LaunchAgents on macOS), and sets one theme in all of them:

```
yay -S soroi-setup-bin && soroi-setup                                                  # Arch
curl -fsSL https://desktop.soroi.dev/install.sh | sh -s -- --deb soroi-setup && soroi-setup  # Debian, Ubuntu
```

Homebrew on macOS. Each app gets its formula with its next release. Lookout, Dayglass and Notes
have one now:

```
brew tap soroistack/soroi-desktop https://github.com/soroistack/soroi-desktop
brew install lookout dayglass soroi-notes
brew install soroistack/soroi-desktop/latch   # the full name, when homebrew-core has the same name
```

Background apps start at every login with `brew services start <app>`: Dayglass in the menu
bar, the Tidings daemon, the Skyline bar, the Beacon clipboard history and the Backdrop clock.
`brew install soroistack/soroi-desktop/soroi-setup && soroi-setup` does the same for the apps
you pick.

On GNOME, KDE, Xfce and other desktops that frame windows, the apps draw their own title bar
in the app's theme. Pick the buttons (circles, colored dots, squares or icons only) and their side
in Tailor under Appearance, or right-click the bar. The choice is shared by every app, in `~/.config/soroi-desktop/window`:

```
title_bar = auto     # auto: own bar except on tiling compositors; own; system: the desktop's frame
buttons = circles    # circles, dots, squares or plain
side = auto          # auto follows GNOME's button layout; left or right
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
crates/popover/    soroi-desktop-popover: closes a popover on a click outside it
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
