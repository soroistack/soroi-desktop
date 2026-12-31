# Twofold

See what your AI agent changed: the old and the new version next to each other, with the changed part marked. Go through
the changes with the arrow keys.

![A café page before and after, with a box around the button that changed](docs/page.png)

- **Anything you can look at**: web pages, pictures, and programs or games that run in the two panes. All of them are live.
  Click, type and play.
- **Both at once**: a scroll moves both pages. "Act on both" sends each key and click to both sides, so two versions of a
  game play the same moves.
- **What changed is marked**: the agent names the part. Between two pictures, Twofold finds it when the agent does not.
- **One place, two versions**: Space flips between them in one pane, so a small shift jumps out.
- **Any width**: W lays the pages out as a phone, a tablet or a desktop.

![Two versions of a small game with the star that only the new one can reach](docs/game.png)

## Install

Arch Linux, from the AUR:

```
yay -S soroi-twofold-bin
```

It uses the Chromium library of [Rove](../rove) for web pages, so Rove comes with it. From source:
`scripts/install.sh twofold`.

## Use

Tell your agent: "Show me the changes with Twofold. Run `twofold --guide` first." It writes a review and checks it.

```
twofold review.json                                    # the changes that the agent listed
twofold http://localhost:3000 http://localhost:3001    # two pages
twofold old.png new.png                                # two pictures
twofold --run ./game-old ./game-new                    # two programs
twofold --demo                                         # a made-up review to try it
```

For agents: `--guide` explains the file, and `--check` opens every change without a window, says what is wrong and saves
pictures.

| Key | What it does |
| --- | --- |
| `→` `←` or `J` `K` | Next and last change |
| `Space` `F` | One pane: flip between before and after, or back to two panes |
| `H` | Highlights on and off |
| `S` `M` | Scroll together, act on both |
| `W` | Width of the pages |
| `D` | The design in place of the old version |
| `B` | Back to the last page, after you followed a link |
| `R` `L` | Start the change again, list of changes |

Each page has arrows for back and forward, and the side buttons of a mouse work too.
A click in a pane gives it the keyboard. A click outside of it or Ctrl+Alt takes it back. Until then these keys work with
Alt. In a web page the letters work without Alt too, unless you type in a field or the page uses the key itself.
A click on the title, the description or the address of a page copies it.
In a picture, the wheel zooms, a drag moves it and a double click shows all of it.

## Limits

- Linux only. Programs in the panes need Wayland. A program that knows only X11 does not open.
- Each side has its own browser, with its own cookies. Your logins from other browsers are not there.
- An agent decides which commands run in a review. Open only reviews that your own agent wrote.

## Files

- `~/.config/twofold/settings`: the theme, highlights, scrolling, the width of pages and `crash_reports`, a report to the Soroi team after a crash.
- `~/.local/share/twofold`: the reviews you opened, and the cookies of the two browsers.

## Develop

```
cargo run -p twofold -- --demo                   # with a window
cargo run -p twofold -- --check --demo shots     # without one, into pictures
cargo test -p twofold                            # needs no Chromium
cargo test -p twofold -- --ignored               # opens the demo for real, needs a graphics card
```

The panes are two small Wayland displays inside Twofold (`src/desk.rs`), so a program needs no changes to run in one.
Web pages run in `twofold-web`, which is the only part that loads Chromium. It looks for the library in `/usr/lib/rove`,
or in the folder that `CEF_PATH` names while it is built. `apps/twofold/scripts/fetch-cef.sh <folder>` downloads it.
