# Twofold

See what your AI agent changed: the old and the new version next to each other, with the changed part marked. Go through
the changes with the arrow keys, and say of each one if it is good.

![A café page before and after, with a box around the button that changed](docs/page.png)

- **Anything you can look at**: web pages, pictures, and programs or games that run in the two panes. All of them are live.
  Click, type and play.
- **Both at once**: a scroll moves both pages. "Act on both" sends each key and click to both sides, so two versions of a
  game play the same moves.
- **What changed is marked**: the agent names the part. Without a name, Twofold finds the differences between two pictures
  itself, and X does it for pages and programs.
- **One place, two versions**: Space flips between them in one pane, so a small shift jumps out.
- **Your answer goes back**: G is "looks good", C is a note on what needs work. The agent reads them, or Y copies them.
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

For agents: `--guide` explains the file, `--check` opens every change without a window, says what is wrong and saves
pictures, and `--notes` prints your answers.

| Key | What it does |
| --- | --- |
| `→` `←` or `J` `K` | Next and last change |
| `G` `C` | Looks good, needs work |
| `Y` | Copy the notes for the agent |
| `Space` `F` | One pane: flip between before and after, or back to two panes |
| `H` | Highlights on and off |
| `S` `M` | Scroll together, act on both |
| `W` | Width of the pages |
| `X` | Find the differences |
| `D` | The design in place of the old version |
| `R` `L` | Reload, list of changes |

A click in a pane gives it the keyboard, and Ctrl+Alt takes it back. Until then these keys work with Alt.
In a picture, the wheel zooms, a drag moves it and a double click shows all of it.

## Limits

- Linux only. Programs in the panes need Wayland. A program that knows only X11 does not open.
- Each side has its own browser, with its own cookies. Your logins from other browsers are not there.
- An agent decides which commands run in a review. Open only reviews that your own agent wrote.

## Files

- `~/.config/twofold/settings`: the theme, highlights, scrolling and the width of pages.
- `~/.local/share/twofold`: your answers, and the cookies of the two browsers.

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
