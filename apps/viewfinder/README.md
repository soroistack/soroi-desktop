# Viewfinder

Screenshots and screen recordings for Hyprland. Press one key, select an area, then mark it up
or record it. Viewfinder replaces a grim + slurp + swappy setup and a wf-recorder script with
one tool.

![Select an area](docs/select.png)

- **Select**: the screen freezes, so menus and tooltips stay put. Drag an area, click a window
  to take that window, or press A for the whole screen. Drag the handles to adjust it.
- **Copy** (C): saves the picture to `~/Pictures` and copies it at once.
- **Mark up** (Enter): opens the editor with arrows, boxes, ellipses, a pen, a marker,
  highlights that make an area lighter or darker, text labels, numbered steps, pixelation for secrets, and crop. Enter saves to `~/Pictures`
  and copies the result. Every mark stays editable until you save: select it to move it,
  recolor it or delete it.
- **Record** (R): records the area to `~/Videos` at 30 frames per second, with VAAPI when the
  GPU has it. A small bar next to the area shows the time, and a line marks what is recorded.
  Neither shows up in the video.
- **Stop**: click Stop in the bar, press Super + Esc, or press the same key again. The file is
  copied, and the trimmer opens. The trash throws the video away.
- **Trim**: drag the yellow handles to cut the start and the end, and crop the picture if you
  like. Enter saves and copies the video, Esc keeps it as it is. Then Burrow shows the file, or
  your default file manager when Burrow is not installed.

A recording of a whole screen puts the bar on your other screen. With one screen only, the bar
hides, and comes back when the pointer touches the middle of the bottom edge.

Viewfinder binds Super + Esc only while it records, and Super + Shift + Esc when you use the
first one for something else. This needs Hyprland with a Lua config.

![Record](docs/record.png)

![Mark up](docs/edit.png)

![Trim](docs/trim.png)

Themes: Rosé Pine (main, moon, dawn), Catppuccin Mocha and Latte, Tokyo Night, Gruvbox Dark,
Nord and Dracula. *System*, the default, follows your GTK theme.

## Install

```
yay -S soroi-viewfinder-bin    # prebuilt
yay -S soroi-viewfinder        # builds from source
```

Or from source, in the repository root:

```
scripts/install.sh viewfinder
```

It needs `grim`, `wf-recorder`, `ffmpeg`, `wl-clipboard` and `notify-send`.

### Hyprland

Bind it to the Print key:

```lua
hl.bind("Print", hl.dsp.exec_cmd("viewfinder"))
```

Viewfinder sets its own window rules: the overlay opens fullscreen without the open animation,
and the editor and the trimmer float in the middle of the screen. No `window_rule` is needed.

## Use

```
viewfinder               select an area; stops the recording when one runs
viewfinder edit <png>    mark up an image, saved as <name>-edited.png
viewfinder trim <video>  trim a video, saved as <name>-edited.mp4
viewfinder stop          stop the recording and open the trimmer
```

| Where    | Keys                                                                                    |
| -------- | --------------------------------------------------------------------------------------- |
| Select   | Enter mark up, C copy, R record, A whole screen, Esc cancel                             |
| Record   | Super+Esc stop                                                                          |
| Editor   | V select, A arrow, R box, E ellipse, P pen, M marker, H highlight (H again: lighter or darker), T text, N step, X pixelate, C crop |
| Editor   | 1 to 8 pick a color (highlight: 1 lighter, 2 darker), Shift draws straight lines and squares, Ctrl+Z undo, Ctrl+C copy, Enter save, Esc close |
| Trimmer  | Space play, I and O set the cut, arrows step one frame (Shift: one second), C crop       |

## Develop

```
cargo run -p viewfinder -- edit some.png
cargo test -p viewfinder
scripts/shot.sh /tmp/edit.png edit some.png --sample   # screenshot on a hidden Hyprland output
```

`VIEWFINDER_DRY=1` keeps test runs away from the clipboard, the notices, `~/Pictures`,
`~/Videos` and the screen. Each of those steps prints what it would do.
