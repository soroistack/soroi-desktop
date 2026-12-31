# Tether

A fast GPU terminal that works like Kitty: the same shortcuts, the same config syntax and the
same protocols.

![Tether with Neovim and two splits](docs/splits.png)

- **Fast**: draws with the GPU through wgpu. The first frame shows in about 60 ms, and long
  output scrolls as fast as in Kitty.
- **Tabs and splits**: Kitty's shortcuts. The tab bar shows only with two or more tabs. There
  you close a tab with its ×, add one with +, and drag tabs to reorder them. Splits are
  separated by tone, and you drag the gap to resize.
- **Protocols**: the Kitty keyboard protocol, Kitty graphics, true colour, OSC 8 links, OSC 52
  copy, bracketed paste and synchronized output.
- **Keyboard**: dead keys and compose work, so `~` on an Estonian or German layout types as it
  should.
- **Fonts**: ligatures, fallback for missing glyphs, colour emoji, and box drawing that always
  lines up.
- **Shell integration** for bash, zsh and fish: jump between prompts and open the last command's
  output in a pager.
- **Search** the scrollback with a regex, click links and file paths, and copy on select.

## Install

```
yay -S soroi-tether-bin    # prebuilt
yay -S soroi-tether        # builds from source
```

Install `kitty-terminfo` too: then Tether sets `TERM=xterm-kitty` and programs know every
feature. Without it Tether uses `xterm-256color`.

From source (Rust 1.88 or newer), in the repository root:

```
scripts/install.sh tether
```

## Use

```
tether                         # your shell
tether -d ~/Code               # in a folder
tether -e htop                 # a program instead of the shell
tether --hold -e make test     # keeps the pane open after the program exits
```

| Keys                       | Does                                  |
| -------------------------- | ------------------------------------- |
| Ctrl+Shift+T / W           | New tab / close the pane              |
| Ctrl+Shift+Enter           | Split                                 |
| Ctrl+Shift+] / [           | Next / previous pane                  |
| Ctrl+Shift+Right / Left    | Next / previous tab                   |
| Ctrl+Shift+C / V           | Copy / paste                          |
| Ctrl+Shift+F               | Search the scrollback                 |
| Ctrl+Shift+Z / X           | Previous / next prompt                |
| Ctrl+Shift+G               | The last command's output in a pager  |
| Ctrl+Shift+= / - / Backspace | Bigger / smaller / reset font       |
| Ctrl+Shift+P               | Command palette, with the settings    |

## Config

`~/.config/tether/tether.conf` uses Kitty's syntax and option names: `font_family`,
`font_size`, `background_opacity`, `cursor_shape`, `color0` to `color15`, `map` and the rest.
`include` works. Tether reloads the file when it changes. `theme` picks a built-in theme
(`rose-pine`, `catppuccin-mocha`, `tokyo-night`, `gruvbox-dark`, `nord`, `dracula` and more);
colour lines override it. `crash_reports no` turns off the report Tether sends after a crash.
