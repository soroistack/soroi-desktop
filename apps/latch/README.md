# Latch

A lock screen for Wayland compositors with the session lock protocol (`ext-session-lock-v1`):
Hyprland, Sway, river, niri, labwc and others. It shows your wallpaper blurred, a large clock and a
quote of the day. A password field fades in when you type. A drop-in for a simple hyprlock setup.

![Latch](docs/lock.png)

- **Blurred wallpaper**, toned like Hyprland's blur, on every screen.
- **Clock** at the bottom right and a **quote of the day** from a text file, one line per day.
- **Password field** in the Soroi look: dots that pop in, a pulse while PAM checks, a shake and the
  reason on a failure, and a note when Caps Lock is on. The field hides when it is empty.
- **Light on the CPU**: the blurred screen is drawn once a minute and cached. A field animation
  sends only the field's rectangle, at 30 frames per second. With nothing to animate, Latch wakes
  four times a second to check the clock.
- **Password window** in the same look for every app that asks for admin rights, with `latch-agent`.
- **Fails closed**: if Latch crashes, the compositor keeps the session locked.

## Use

```
latch                          # lock now
latch --preview out.png        # draw one frame to a PNG, without locking
LATCH_DEBUG=1 latch            # log keys (never their text) and redraws to stderr
```

With hypridle:

```
general {
    lock_cmd = pidof latch || latch
    before_sleep_cmd = loginctl lock-session
}
```

In Hyprland, bind a key to `loginctl lock-session`. Set `misc:allow_session_lock_restore = true`,
so you can start Latch again from a TTY if it ever crashes.

## Password window

![The password window](docs/agent.png)

`latch-agent` is a polkit agent. It runs in the background and opens a window when an app asks for
admin rights, for example through `pkexec`. The window shows which app asks and what it wants to run.
Enter confirms and Escape cancels. The password goes to polkit's own helper, which checks it.

Start it with your session, instead of another agent like polkit-kde-agent or hyprpolkitagent. In
Hyprland:

```lua
hl.on("hyprland.start", function()
  hl.exec_cmd("latch-agent")
end)
```

It needs Linux, polkit and a compositor with the layer shell protocol (`wlr-layer-shell`).

## Settings

`~/.config/latch/settings`, one `key = value` per line. Every key is optional.

```
wallpaper = ~/Pictures/wall.jpg     # JPEG, PNG or WebP. Empty: the theme's base color
quotes = ~/quotes.md                # one quote per line
theme = rose-pine                   # any Soroi palette, or system
clock_font = sans-serif:semibold    # fontconfig patterns, as fc-match takes them; empty: the bundled Geist
quote_font = sans-serif
pam_service = latch                 # default: latch, hyprlock, swaylock or login
```

The packages install `/etc/pam.d/latch`. From source, Latch uses the hyprlock or swaylock PAM file
when it finds one, else `login`.

## Keys

| Key                              | Does                   |
| -------------------------------- | ---------------------- |
| Enter                            | check the password     |
| Backspace                        | delete one character   |
| Escape, Ctrl+Backspace, Ctrl+U   | clear the field        |

## Build

```
cargo build --release -p latch
cargo test -p latch                 # the PAM tests use their own config, not your login
scripts/shot.sh                     # redraw docs/lock.png
```
