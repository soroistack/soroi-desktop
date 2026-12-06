# Headroom

See what fills your disks. Headroom scans a folder or a whole disk and draws it as a sunburst,
like Filelight: the center is the folder, each ring is one level deeper, and the size of each
slice is the space it takes. In the style of [Lookout](../lookout).

![Headroom overview](docs/overview.png)

- **Opens on your main disk**: Headroom scans the disk that holds your home folder, not `/boot`
  or whatever mount comes first. The Disks button lists every mounted disk with its used and free
  space, your home folder and a field for any other folder.
- **Free space always in view**: the top bar shows how much space is left on the disk that holds
  the folder, with a usage bar. It reads the disk again every 5 seconds.
- **Opens at once**: every scan is saved. The next time, Headroom shows the saved sizes at once
  and scans again in the background, then swaps in the new sizes and keeps your place. The saved
  copy keeps everything above about a millionth of the scan and merges the rest of each folder
  into one "smaller items" entry, so ten million files take about 10 MB in `~/.cache/headroom`.
- **Sunburst**: five rings deep. Folders take the color of their angle, files are a greyed
  version of it, and items too small to see merge into one grey slice per folder. The larger
  slices get a label with their size.
- **Zoom in**: click a folder to make it the center. Click the center, press Backspace or use
  the breadcrumbs to go back up.
- **Fits small windows**: the chart keeps a radius of at least 200 px. It drops its labels first,
  and in a narrow window the contents move below the chart.
- **Contents list**: the side panel lists the folder, largest first, with each item's size and
  share. Hovering a row lights up its slice, and the other way round.
- **Act on it**: open the selected item in the file manager, copy its path, or move it to the
  trash (`gio trash`, so you can restore it). The chart updates at once, without a new scan.
- **Fast and honest sizes**: the scan reads folders on several threads and counts the space on
  disk, like `du`: hard links count once, and the scan stays on one filesystem, like `du -x`.
  Other disks mounted below show as grey slices.

![Zoomed into a folder](docs/zoom.png)

## Use

```
headroom                 # scan the disk that holds your home folder
headroom ~/Downloads     # scan a folder
headroom --disks         # start on the list of disks
headroom --print ~       # print the largest items as text and save the scan, no window
```

| Key                 | Does                                |
| ------------------- | ----------------------------------- |
| Click a folder      | Zoom in                             |
| Backspace, Alt+Left | Up one folder                       |
| Up, Down            | Select in the list                  |
| Enter               | Open the selected folder            |
| Ctrl+O              | Show the selection in the file manager |
| Ctrl+C              | Copy the path                       |
| Del                 | Move to the trash, after a question |
| Ctrl+R, F5          | Refresh: scan again, read the disks again |
| Ctrl+D              | Back to the list of disks           |

A scan of ten million files needs about 750 MB of memory.

## Develop

```
cargo run -p headroom -- --demo            # made-up home folder, for screenshots
scripts/shot.sh docs/overview.png --demo   # screenshot on a hidden Hyprland output
cargo test -p headroom
```

`--demo` also takes `--focus <path>`, `--select <path>`, `--confirm`, `--disks` and
`--theme <name>`, so every screen can be shot without real files.
