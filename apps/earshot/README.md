# Earshot

A clean volume control for Linux. It does what pavucontrol and pwvucontrol do, on one screen:
outputs and the apps that play on the left, inputs and the apps that record on the right.

![Earshot](assets/screenshots/main.png)

- **Devices**: volume up to 150 %, mute, the default device, and the port (speaker or headphones).
- **Apps**: volume and mute for each app, and the output or input it uses. Recording apps can
  also record an output through its monitor.
- **Live levels**: a meter under every slider. It turns gold near clipping and red at clipping.
- **Channels**: one slider for all channels, or one slider for each channel.
- **Profiles**: sound card profiles, for example a Bluetooth codec or HDMI.
- **Themes**: Rosé Pine (main, moon, dawn), Catppuccin Mocha and Latte, Tokyo Night,
  Gruvbox Dark, Nord and Dracula. *System*, the default, follows your GTK theme, like Lookout.
- **Light on the machine**: written in Rust. It redraws only when something changes, and uses
  no CPU while nothing plays.

It talks to PipeWire through pipewire-pulse, and to PulseAudio directly.

## Install

```
yay -S soroi-earshot-bin    # prebuilt
yay -S soroi-earshot        # builds from source
```

From source (Rust 1.88 or newer, and libpulse), in the repository root:

```
scripts/install.sh earshot
```

Then run `earshot`, or open it from your app launcher.

## Use

| Action                         | How                                  |
| ------------------------------ | ------------------------------------ |
| Set a volume                   | Drag or click the slider             |
| Step 5 %                       | Mouse wheel over the slider          |
| Back to 100 %                  | Double-click the slider              |
| Default output volume          | `↑` `↓` (or `+` `-`)                 |
| Mute the default output        | `M`                                  |
| Make a device the default      | Hover its card, then *Set default*   |
| Move an app to another device  | The device menu on the app's card    |
| Close a menu                   | `Esc`                                |

![Card profiles](assets/screenshots/profiles.png)

![Rosé Pine Dawn, with a slider per channel](assets/screenshots/dawn.png)

## Develop

```
cargo run                 # this machine
cargo run -- --demo       # made-up devices and apps, for screenshots
cargo test
```

`scripts/shot.sh <out.png> [args]` takes a screenshot on a hidden Hyprland output. Add
`--menu profiles`, `--menu output`, `--menu theme`, `--channels` or `--pointer x,y` (a hover) to show those parts.

`cargo test -- --ignored` runs commands against the real audio server. Load a test sink first:
`pactl load-module module-null-sink sink_name=earshot_test`.

## License

MIT
