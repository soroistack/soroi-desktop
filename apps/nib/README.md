# Nib

A fast code editor for the terminal, with Vim keys. Language servers, search, a file tree, git and
formatting are built in, so there are no plugins to pick, update or repair.

![Nib with a file tree and a completion menu](docs/editor.png)

- **Vim keys**: motions, operators, counts, registers, macros, marks, text objects, block selection,
  `:s` with a live preview and `:g`. They are compared with Neovim key by key.
- **Language servers**: completion, errors, definitions, references, rename, code actions and
  symbols. Nib finds the servers in the project, in Mason's folder and in `PATH`, and never
  downloads one.
- **Search**: files, text, symbols, keys and open files in one picker with a preview.
- **Git**: change marks, blame after the line, staging by hunk, side-by-side diffs, merge conflicts,
  file history and a commit graph.
- **Terminal**: a shell below your files, or any command in a window with `:terminal`.
- **Markdown preview**: the page in your browser follows your typing and your cursor.
- **Format on save** with the project's own formatter: prettier, oxfmt, Pint, black or stylua, else
  the language server.
- **Sessions**: `nib` in a folder opens the files you had there last time. Undo survives a restart.
- **Fast**: the text of a file shows in 3 ms and its colours in 70 ms. Our Neovim with plugins needs
  230 ms.

## Install

```
yay -S soroi-nib-bin
```

Debian and Ubuntu: `sudo apt install soroi-nib` from the Soroi apt repository. macOS:
`brew install soroistack/soroi-desktop/nib`. Text search needs ripgrep. File icons need a Nerd Font.

## Use

```
nib                 # the files of last time in this folder
nib src/main.rs:42  # a file at a line
nib -R file         # read only
git diff | nib -    # text from a pipe
```

Space is the leader key. Press it and wait: Nib shows what comes next. `:help` lists every key.

| Keys                   | What they do                                 |
| ---------------------- | -------------------------------------------- |
| `Space s f`            | Search files                                 |
| `Space s g`            | Search text in the project                   |
| `Space Space`          | Open files                                   |
| `\`                    | File tree: `a` new, `r` rename, `d` trash    |
| `gd` `grr` `grn` `gra` | Definition, references, rename, code actions |
| `K`                    | Documentation                                |
| `]c` `[c`              | Next and last change                         |
| `Space g v`            | Diff of the project                          |
| `Space g s`            | Stage the hunk                               |
| `Space g l`            | Commit graph                                 |
| `Space c o` `Space c t` | Keep our side or theirs of a merge conflict |
| `Space t t`            | Terminal                                     |
| `Space t m`            | Markdown preview                             |
| `sa` `sd` `sr`         | Add, delete and replace surroundings         |

## Settings

`~/.config/nib/settings` has one `name = value` per line. `:Settings` opens it, with every option
written out. Nib reads it again when you save.

```
theme = rose-pine-moon
scroll_off = 5
map <leader>w = :w<CR>
server.eslint = off
formatter.python = ruff format -
```

There is no plugin system and no script language.

## Develop

```
cargo run -p nib -- some-file
NIB_STATE_DIR=/tmp/nib cargo run -p nib   # keeps the test away from your sessions
cargo test -p nib
```

The highlight queries in `queries/` come from nvim-treesitter (Apache License 2.0).
