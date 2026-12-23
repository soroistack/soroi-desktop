# Tailor

Settings and appearance for a Hyprland desktop, in one window. On a fresh install this is what
you otherwise set up by hand with nwg-look, qt6ct, Kvantum Manager and a few `gsettings` calls.
Every change applies at once. There is no Apply button.

- **Appearance**: light or dark preference, the title bar of Soroi apps (who draws it, button style, side), GTK theme, icon theme, Qt style and Kvantum theme.
  Each theme shows as a small window drawn in its own colors, and each icon theme with its real icons.
- **Fonts**: interface and monospace family and size, with a preview in the font itself, plus
  smoothing and hinting.
- **Cursor**: theme with its real cursor images, size, and an optional sharper hyprcursor theme
  for Hyprland itself.
- **Keyboard**: layouts and variants in order, the keys that switch layouts, what Caps Lock does,
  the Compose key, repeat delay and rate.
- **Shortcuts**: keys that open your apps. Pick an app, press a key. Tailor shows what a taken key
  runs now and asks before it replaces it. Only on Hyprland with a `hyprland.lua`: other desktops
  do not show the page.
- **Mouse and touchpad**: pointer speed and acceleration, natural scrolling, tap to click,
  ignore while typing and touchpad scroll speed.
- **Brightness and night light**: the laptop panel through GNOME or KDE, else logind (no root),
  external screens through `ddcutil`, and night light on a schedule or always on through
  `hyprsunset`. Lineup uses the same brightness code.
- **Default apps**: web browser, files, terminal, text editor, images, video, music, PDF, spreadsheets, documents, Markdown and mail.
- **Network**: the local IP addresses and DNS servers of each connection, and the public IP. Set your
  own DNS servers for a connection, or go back to automatic. Needs NetworkManager. Tailor asks
  Cloudflare (`1.1.1.1`) for the public IP when you open the page or click Check again, never in the background.
- **Claude**: lets the Claude app on your phone or the web use this computer through your Soroi
  account. Off until you turn it on. You allow each tool and folder, see every request, and cut the
  access with one switch. Needs `soroi-mcp`, whose README says how it works.

## Where settings go

| Setting                         | Written to                                                                                                  |
| ------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| GTK theme, icons, fonts, cursor | `gsettings`, `~/.config/gtk-3.0/settings.ini`, `~/.config/gtk-4.0/settings.ini`, xsettingsd if you use it  |
| Default cursor for X11 apps     | `~/.icons/default/index.theme`                                                                              |
| Qt style, icons, fonts          | `~/.config/qt6ct/qt6ct.conf`, `~/.config/qt5ct/qt5ct.conf`                                                  |
| Kvantum theme                   | `~/.config/Kvantum/kvantum.kvconfig`                                                                        |
| Keyboard, touchpad, cursor env  | `~/.config/hypr/tailor.lua`, applied live with `hyprctl`                                                    |
| Shortcuts                       | `~/.config/hypr/tailor.lua`. The binds they replace stay in your config and come back when you remove one |
| Night light                     | `~/.config/hypr/hyprsunset.conf`, and a `hyprsunset` autostart in `tailor.lua`                              |
| Default apps                    | `~/.config/mimeapps.list`, and `~/.config/xdg-terminals.list` for the terminal                              |
| DNS servers                     | The connection's NetworkManager profile, with `nmcli`. Applied without a reconnect                          |

Tailor edits these files in place. Keys it does not own and comments stay as they are.

On the first Hyprland change, Tailor adds `require("tailor")` at the end of `hyprland.lua`, so
its values win over earlier ones. It also comments out `gsettings set ... cursor-theme` and
`cursor-size` startup lines, which would put the old cursor back at each login. Before that first
edit it saves `hyprland.lua.before-tailor`. A `hyprsunset.conf` you wrote by hand is kept as
`hyprsunset.conf.before-tailor`.

`tailor.lua` also sets `QT_QPA_PLATFORMTHEME=qt6ct` and `QT_STYLE_OVERRIDE`, so Qt apps follow
these settings after the next login.

With `hyprland.conf` instead of `hyprland.lua`, Hyprland changes apply but last until you log out.

## Install

Needs Hyprland, fontconfig and xdg-utils. Optional: NetworkManager for the Network page, `hyprsunset` for night light
(Tailor can install it), `qt6ct` and `kvantum` for Qt apps, `ddcutil` and the `i2c-dev` module for
external screen brightness.

```
cargo build --release -p tailor
scripts/install.sh tailor
```

## Use

```
tailor                     # opens on Appearance
tailor --page keyboard     # appearance, fonts, cursor, keyboard, shortcuts, pointer, display, apps, network or claude
tailor --print             # prints the tailor.lua it would write from the current settings
```

Keys: `Ctrl 1` to `Ctrl 9` or `Ctrl ↑` `Ctrl ↓` switch pages, `F5` reads everything again.

## Development

`--demo` shows made-up settings and changes nothing. `scripts/shot.sh <out.png> --demo --page fonts`
takes a screenshot on a hidden Hyprland output. `TAILOR_CONFIG_DIR=/tmp/x tailor` writes every
file under that folder and runs no `gsettings` or `hyprctl` changes.
