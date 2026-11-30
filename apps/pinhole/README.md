# Pinhole

A fast image viewer. Open an image and Pinhole shows the other images of its folder in a filmstrip
below it. The next and previous images load in the background, so arrow keys feel instant.

![Pinhole with the filmstrip](docs/viewer.png)

- **Zoom and pan**: the mouse wheel and touchpad pinch zoom at the pointer. Drag to pan. A double
  click switches between the fit and the real size. 100 % means one image pixel per screen pixel,
  also on HiDPI screens.
- **Filmstrip**: square thumbnails of the folder in natural name order (`img2` before `img10`).
  Only the visible ones load, and they are cached in `~/.cache/pinhole`, so big folders open fast.
- **Details**: size, type, dimensions and the photo data from EXIF: date taken, camera, lens,
  exposure and the location, with a link to OpenStreetMap.
- **Photos stand up**: the EXIF orientation of phone photos is applied. R turns the view.
- **Animations**: GIF and animated WebP play.
- **Slideshow**, **fullscreen**, **move to trash** (`gio trash`) and **copy the image**
  (`wl-copy`).
- **Follows the folder**: new, renamed and removed files show up within two seconds.
- **Themes**: Rosé Pine (main, moon, dawn), Catppuccin Mocha and Latte, Tokyo Night,
  Gruvbox Dark, Nord and Dracula. *System*, the default, follows your GTK theme.

Formats: JPEG, PNG, GIF, WebP, BMP, TIFF and ICO. Images larger than the GPU texture limit (often
16384 px) are shown reduced. The details panel says so.

![Details panel in Rosé Pine Dawn](docs/details.png)

## Install

```
yay -S soroi-pinhole-bin    # prebuilt
yay -S soroi-pinhole        # builds from source
```

From source (Rust 1.88 or newer), in the repository root:

```
scripts/install.sh pinhole
```

To make it the default image viewer:

```
xdg-mime default pinhole.desktop image/jpeg image/png image/gif image/webp image/bmp image/tiff
```

## Use

```
pinhole                 # your Pictures folder
pinhole photo.jpg       # the photo, with the rest of its folder
pinhole ~/Screenshots   # the first image of a folder
pinhole --info photo.jpg
pinhole --demo          # sample images in a temp folder
```

You can also drop an image or a folder on the window.

| Key                            | Does                                    |
| ------------------------------ | --------------------------------------- |
| Right, Space, Page Down        | Next image                              |
| Left, Backspace, Page Up       | Previous image                          |
| Home, End                      | First and last image                    |
| `+` `-`                        | Zoom in and out                         |
| `0` `1` `2`                    | Fit, 100 %, 200 %                       |
| Up, Down                       | Pan a zoomed image                      |
| R, Shift+R                     | Turn right and left (the file stays)    |
| F, F11                         | Fullscreen                              |
| I                              | Details                                 |
| T                              | Filmstrip                               |
| S, F5                          | Slideshow. Click its tag to change time |
| Delete                         | Move to the trash                       |
| Ctrl+C                         | Copy the image                          |
| Esc                            | Close the menu, leave fullscreen        |
| Ctrl+Q, Ctrl+W                 | Quit                                    |

Settings live in `~/.config/pinhole/settings`: the theme, the filmstrip, the details panel and the
slide time.

## Screenshots for this README

`scripts/shot.sh` renders the window on a hidden Hyprland output and saves a PNG:

```
cargo build --release -p pinhole
apps/pinhole/scripts/shot.sh apps/pinhole/docs/viewer.png --demo
apps/pinhole/scripts/shot.sh apps/pinhole/docs/details.png /tmp/pinhole-demo/03-dusk.png --details --theme rose-pine-dawn
```
