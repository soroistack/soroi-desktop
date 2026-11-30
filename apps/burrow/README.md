# Burrow

A fast, keyboard-friendly file browser for Linux, in the Lookout look. Places and drives on the
left, the folder in the middle, a preview and the details of what you select on the right.

![Burrow showing a folder of pictures with an image preview](docs/pictures.png)

- **Browse fast.** Folders list on a thread, so big folders never freeze the window. Type a name to
  jump to it, `/` to filter, `Ctrl+L` to type a path with Tab completion.
- **Search everything.** `Ctrl+F` finds files and folders by name on the whole system as you type,
  with the best match first. It works from an index, so 15 million entries take about 10 ms.
- **See before you open.** Images and text files preview in the side panel. Folders show how many
  items they hold.
- **Safe changes.** Delete moves to the freedesktop trash, the same one your other file managers use,
  and `Ctrl+Z` puts it back. Copies never overwrite: a taken name gets ` (copy)`.
- **Kind tabs.** All, Folders, Images, Documents, Media and Code, with counts. `Tab` steps through them.
- **Drives.** Mounted drives with free space, and GTK bookmarks from Nautilus and the file chooser.
- **Themes.** Follows your GTK theme, or pick Rosé Pine, Catppuccin, Tokyo Night, Gruvbox, Nord or Dracula.

## Keys

| Key                         | Does                                   |
| --------------------------- | -------------------------------------- |
| `Enter`, double click       | Open a folder, or a file in its app    |
| `Backspace`, `Alt+Up`       | Up one folder                          |
| `Alt+Left`, `Alt+Right`     | Back and forward (mouse buttons too)   |
| `F2`                        | Rename                                 |
| `Del`                       | Move to trash (`Shift+Del` skips it)   |
| `Ctrl+Z`                    | Put back what you just trashed         |
| `Ctrl+C`, `Ctrl+X`, `Ctrl+V`| Copy, cut, paste                       |
| `Ctrl+Shift+C`              | Copy the path                          |
| `Ctrl+Shift+N`              | New folder                             |
| `Ctrl+A`, `Shift+arrows`    | Select all, select a range             |
| `Ctrl+F`                    | Search files and folders everywhere    |
| `/`                         | Filter this folder                     |
| `Ctrl+L`                    | Type a path                            |
| `Ctrl+H`                    | Show hidden files                      |
| `F4`                        | Open a terminal here                   |
| `F5`                        | Reload                                 |

Copy puts the file paths on the clipboard as text too, so you can paste them into a terminal.
Paths copied as text in another app paste as files. Files dropped on the window are copied in.

## Search

![Burrow searching for files by name](docs/search.png)

Type parts of the name in any order. Every word must match the name or a folder in the path, so
`burrow main` finds `apps/burrow/src/main.rs`. Names that match whole come first, then names that
start with a word. Hidden folders and folders that tools fill, like `node_modules`, `.git` and cargo's
`target`, come last, but they are found.

| Key            | Does                                               |
| -------------- | -------------------------------------------------- |
| `Tab`          | Everywhere, Home or This folder                    |
| `Up`, `Down`   | Pick a result while you type                       |
| `Enter`        | Open it                                            |
| `Ctrl+Enter`   | Show it in its folder                              |
| `Ctrl+Shift+C` | Copy its path                                      |
| `Esc`          | Close the search                                   |

The first search reads the disk once and saves the index in `~/.cache/burrow/index`. Results show
while it reads. After that the index opens at once, and Burrow only reads the folders that changed. It
checks inside folders like `node_modules` once a week. It skips `/proc`, `/sys`, `/dev`, `/run`,
network mounts and folders you may not read. It searches names, not what is in the files.

## Run

```
burrow                  # your home folder
burrow ~/Downloads      # a folder
burrow ~/notes.txt      # a file, selected in its folder
burrow --search report  # a search of the whole system
burrow --find report    # the same, printed in the terminal
burrow --demo           # a made-up home folder, for screenshots
```

To make Burrow your default file manager:

```
xdg-mime default burrow.desktop inode/directory
```

## Develop

```
cargo run -p burrow -- --demo
cargo test -p burrow
scripts/shot.sh docs/pictures.png --demo Pictures --select Harbour
```

`scripts/shot.sh` renders on a hidden Hyprland output, so no window opens on your screen.
Settings live in `~/.config/burrow/settings`.
