# Uplink

A clean network manager for Linux, in a window. Wi-Fi, wired and VPN connections, live traffic and
your addresses, all on one screen. It drives NetworkManager through `nmcli`, so it works next to
nm-applet, nmtui and GNOME or KDE settings, and changes show up in all of them.

- **Networks**: every Wi-Fi network in range, merged per name, with signal, security and bands.
  Saved networks come first. Saved ones out of range sit in their own list.
- **Connect**: Enter or a double click. Secured networks ask for the password once.
  A wrong password asks again and leaves no broken profile behind.
- **Hidden networks**: join one by its name.
- **Wired and VPN**: wired ports (with "No cable" when unplugged), VPN and WireGuard profiles.
- **Details**: IPv4, gateway, DNS, IPv6 and MAC. Click a value to copy it.
- **Settings per network**: connect automatically, metered, custom DNS (with Cloudflare, Quad9 and
  Google presets), show and copy the saved password, forget.
- **At a glance**: internet status from NetworkManager's connectivity check, download and upload
  speed over three minutes, and your address.
- **Themes**: the same as Lookout. *System* follows your GTK theme.

Passwords go to `nmcli` on stdin, never on the command line, so other users cannot see them in `ps`.

## Install

Needs NetworkManager with `nmcli`.

```
yay -S soroi-uplink-bin    # prebuilt
yay -S soroi-uplink        # builds from source
```

From source (Rust 1.88 or newer), in the repository root:

```
scripts/install.sh uplink
```

It installs the binary into `~/.local/bin`, and the desktop file and icons for your app launcher.

## Develop

```
cargo run                 # this machine
cargo run -- --demo       # made-up networks, for screenshots
cargo test
```

## Keys

| Key               | Action                               |
| ----------------- | ------------------------------------ |
| `/` or `Ctrl F`   | Filter                               |
| `↑` `↓` `PgUp` `PgDn` | Select a network                 |
| `Enter`           | Connect or disconnect                |
| `Del`             | Forget the selected network          |
| `R` or `F5`       | Scan for networks                    |
| `Esc`             | Clear the filter                     |

## Not yet

Enterprise (802.1X) Wi-Fi sign-in, importing VPN files, and editing static IP addresses.
Use `nm-connection-editor` or `nmtui` for those.

`scripts/shot.sh <out.png> [args]` takes a screenshot on a hidden Hyprland headless output.

## License

MIT
