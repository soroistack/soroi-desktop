# Burrow

A fast, keyboard-friendly file browser for Linux, in the Lookout look. Places and drives on the
left, the folder in the middle, a preview and the details of what you select on the right.

![Burrow showing a folder of pictures with an image preview](docs/pictures.png)

- **Browse fast.** Folders list on a thread, so big folders never freeze the window. Type a name to
  jump to it, `/` to filter, `Ctrl+L` to type a path with Tab completion.
- **Search everything.** `Ctrl+F` finds files and folders by name on the whole system as you type,
  with the best match first. It works from an index, so 15 million entries take about 10 ms. `Ctrl+Shift+F` looks at
  the text in files too.
- **See before you open.** Images, text files and archive contents preview in the side panel. Folders show how many
  items they hold.
- **Grid view.** `Ctrl+G` or the button next to the filter shows the folder as a grid: images as
  thumbnails, text and code files with their first lines, everything else as a big icon. Arrow keys move
  through the grid. Burrow remembers the view you used last.
- **Safe changes.** Delete moves to the freedesktop trash, the same one your other file managers use,
  and `Ctrl+Z` puts it back. Copies never overwrite: a taken name gets ` (copy)`.
- **Clean Downloads.** Turn on "Clean up Downloads folder only" in Settings (the gear), and each time
  Burrow opens it moves what did not change for 30 days from your Downloads folder to the trash. It never
  cleans any other folder. A folder in Downloads stays while anything in it is newer, and hidden items stay
  too. `Ctrl+Z` puts everything back.
- **Archives.** Right-click a zip, tar, 7z, rar or iso to extract it here, into its own folder, or to a
  folder you open. An archive with one folder inside lands as that folder, a loose pile gets a folder
  named after the archive. "Compress to zip" packs the selection. Zip, tar (gz, xz, zst, bz2, lz) and 7z
  are read by Burrow itself: they show progress, stop with the button next to it, and ask for the password
  of a locked zip or 7z. Rar, iso, deb and rpm use `bsdtar` (Debian and Ubuntu: `sudo apt install
  libarchive-tools`). The side panel lists what an archive holds.
- **Optimize images.** Right-click images and pick "Optimize or convert" to make smaller JPEG, WebP or
  PNG copies of the selection. It opens the dialog of [Pinhole](../pinhole), so it shows only when
  Pinhole is installed.
- **Kind tabs.** All, Folders, Images, Documents, Media and Code, with counts. `Tab` steps through them.
- **Places.** Home, your XDG folders, Trash and your GTK bookmarks at first. Right-click a folder to
  add it, right-click a place to remove it or to reset the list. Drag a place to move it.
- **Drives.** Mounted drives with free space.
- **Phones and network shares.** The Network part of the sidebar lists plugged-in phones and mounted
  shares. Click one to open it, the eject button disconnects it. "Connect to server" takes an address
  like `smb://nas/photos` or `sftp://me@example.com` and asks for a login when the server wants one.
  Servers you used stay in the list (right-click to forget one). This uses GVfs, like Nautilus:
  `sudo pacman -S gvfs gvfs-mtp gvfs-smb gvfs-dnssd` (Debian and Ubuntu: `sudo apt install gvfs-backends gvfs-fuse`). A phone opens after you unlock it and pick "File transfer".
- **Soroi Files.** Turn it on in Settings (the gear): Connect opens the browser to sign in,
  and Soroi Files shows in the Network part of the sidebar like a share. Open, copy, upload and
  rename work as on any folder. Delete puts items in the Soroi Files trash. It mounts over WebDAV
  through GVfs, so Arch needs `gvfs-dnssd` too.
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
| `Ctrl+Shift+F`              | Search the text in files too           |
| `/`                         | Filter this folder                     |
| `Ctrl+L`                    | Type a path                            |
| `Ctrl+H`                    | Show hidden files                      |
| `Ctrl+G`                    | Switch between list and grid           |
| `F4`                        | Open a terminal here                   |
| `F5`                        | Reload                                 |

`Ctrl+C` copies the files themselves, not their paths. A single image also goes on the clipboard as an
image, so it pastes into chats, editors and browsers. The copy stays after Burrow closes. `Ctrl+Shift+C`
copies the path as text. Files copied in another file manager paste here, and so do paths copied as
text. Files dropped on the window are copied in.

## Search

![Burrow searching for files by name](docs/search.png)

Type parts of the name in any order. Every word must match the name or a folder in the path, so
`burrow main` finds `apps/burrow/src/main.rs`. Names that match whole come first, then names that
start with a word. Hidden folders and folders that tools fill, like `node_modules`, `.git` and cargo's
`target`, come last, but they are found.

| Key            | Does                                               |
| -------------- | -------------------------------------------------- |
| `Tab`          | Everywhere, Home or This folder                    |
| `Ctrl+Shift+F` | Text inside on or off                              |
| `Up`, `Down`   | Pick a result while you type                       |
| `Enter`        | Open it                                            |
| `Ctrl+Enter`   | Show it in its folder                              |
| `Ctrl+Shift+C` | Copy its path                                      |
| `Esc`          | Close the search                                   |

The first search reads the disk once and saves the index in `~/.cache/burrow/index`. Results show
while it reads. After that the index opens at once, and Burrow only reads the folders that changed. It
checks inside folders like `node_modules` once a week. It skips `/proc`, `/sys`, `/dev`, `/run`,
network mounts and folders you may not read.

### Text inside files

![Burrow searching for text inside files, with the matching lines](docs/inside.png)

The search looks at names only, until you turn on **Text inside** in the search field or with
`Ctrl+Shift+F`. Each new search starts with it off. Names still come first. Files with the text follow
as Burrow reads them, each with its first matching line, and the preview opens at that line.

The text must match as you write it, spaces too, in any case. Nothing of it is indexed: Burrow reads
the files, the likely ones first, and stops after 500 matches. Home or This folder is faster than
Everywhere. Binary files, PDF and office files, files over 8 MB, links and folders that tools fill are
not read. A search of This folder inside such a folder does read it.

## File chooser

![Burrow picking images for another app](docs/picker.png)

Burrow can be the window that opens when another app asks for a file, or for a place to save one:

```
burrow --install-portal   # --remove-portal undoes it
```

It serves the file chooser of `xdg-desktop-portal`, with the same places, search and previews. The
command only writes to your home folder and restarts the portal. Browsers, Electron apps, Telegram and
GTK 4 apps use the portal on their own. The command also sets `GTK_USE_PORTAL=1` for GTK 3 apps, and
`standard_dialogs=xdgdesktopportal` in qt5ct and qt6ct for Qt apps, when you use one of them. It prints
what your desktop's own config still needs. Old GTK 3 apps that draw their own dialog keep it.

`Enter` or a double click picks a file, `Ctrl+Enter` picks the open folder, `Esc` cancels. When saving,
`Tab` moves between the name and the files.

## Run

```
burrow                  # your home folder
burrow ~/Downloads      # a folder
burrow ~/notes.txt      # a file, selected in its folder
burrow --search report  # a search of the whole system
burrow --find report    # the same, printed in the terminal
burrow --grep "some text" # the files with this text, printed in the terminal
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
