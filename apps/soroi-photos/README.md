# Photos

Backs up photo folders on this computer to [Soroi Photos](https://photos.soroi.dev). Pick the
folders (Pictures, camera imports, a NAS mount). New and changed photos and videos upload by
themselves, as they are: RAW and video included, up to 8 GB per file. The backup runs in the tray,
with progress, pause and "last synced" in its menu.

![Photos](docs/photos.png)

- **Upload only**: Photos never deletes or changes anything, on this computer or in the library. A
  photo you delete or trash in the library stays there. Deleting a file here leaves the library alone.
- **Sends each file once**: the app hashes each file (SHA-256) and asks Soroi Photos which hashes it
  has, so files already in the library, trashed or Private ones too, are not sent again. A file whose
  size and modified time did not change is not read again.
- **Folders**: subfolders are included. Hidden files and folders (`.thumbnails`, `.Trash`) are skipped.
  Files still being copied wait for the next pass.
- **Tray and menu bar**: `soroi-photos --tray` runs the backup with an icon in the tray (Linux, as a
  StatusNotifierItem) or the menu bar (macOS). The menu shows the file going up, pause, "Sync now" and
  when the last pass finished. A left click opens the window.

![Settings](docs/settings.png)

## Use

```
soroi-photos              # the window: folders, progress and Settings
soroi-photos --tray       # runs the backup in the tray (Linux) or the menu bar (macOS)
soroi-photos --sync-once  # one backup pass in the foreground, then exits. For scripts and cron
soroi-photos --status     # prints "Up to date. Last synced 5 min ago." For status bars
soroi-photos --demo       # made-up folders and progress, for screenshots
```

`scripts/shot.sh <out.png> --demo [--settings]` saves a screenshot from a hidden Hyprland output.

## Runs in the background

The backup runs in the tray process, not in the window. Closing the window does not stop it. "Quit" in
the tray menu stops it until the next login. Settings shows whether it runs now, with "Start backup"
when it does not.

Connecting turns on "Start at login". On Linux with systemd, this is the user service
`~/.config/systemd/user/soroi-photos.service`. It starts with the graphical session and starts again
10 seconds after a crash. Hyprland and Sway start it too: they do not read `~/.config/autostart`.
Without systemd, Photos writes `~/.config/autostart/soroi-photos-tray.desktop` instead. Version 0.1.0
wrote only that file. The next start moves it to the service.

```
systemctl --user status soroi-photos   # runs?
journalctl --user -u soroi-photos      # its log
```

On macOS, `brew services start soroi-photos` keeps the menu bar item running.

## Files

| File                                          | Holds                                                                                          |
| --------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `~/.config/soroi-photos/settings`             | `folder=` (one line per folder), `paused=`, `scan_minutes=`, `theme=`, `server=`, `crash_reports=` |
| `~/.config/soroi-photos/account`              | The Soroi server, API token and e-mail (0600)                                                  |
| `~/.local/share/soroi-photos/index.json`      | Per file: size, modified time, SHA-256 and whether the library has it                          |
| `~/.local/state/soroi-photos/status.json`     | What the backup in the tray does now, for the window and `--status`                            |
| `$XDG_RUNTIME_DIR/soroi-photos-{window,tray}.pid` | The open window and the running tray, so only one of each runs                             |

## Soroi

"Connect to Soroi" opens `<server>/desktop` in the browser. You confirm there, and Soroi Photos makes
an API token (`ph_`, one year) for this computer. The app sends `POST /api/known` with up to 500
hashes, then one `POST /api/upload` per new file, with the computer's time zone in `x-time-zone` so a
photo without EXIF gets the right date. Photos ignores workspaces: the library is yours.
Disconnect forgets the token here. Revoke it in Soroi Account to end it everywhere.
