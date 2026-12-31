# Nib

A minimal code editor with Vim keys, made to review the code your AI agent writes. Read the changes side by
side, comment on lines, and paste the comments back to the agent.

![Nib with the changes of a project side by side and a comment for the agent](docs/editor.png)

- **Review**: `Space g v` opens every change of the project side by side. Mark a file as reviewed and Nib goes to
  the next one. When the agent changes a file again, its mark goes away and the diff updates by itself. The new
  side is the file itself, so you can edit it right there.
- **Comments**: `Space a` writes a comment on a line or a selection. `Space y` copies them all as one message for
  the agent, with the file, the line and the code.
- **Nothing to memorize**: Space shows what comes next, and `:` finds every command by its name. Vim commands
  like `:w` and `:s` work in the same box. To quit, close the window. Files save themselves.
- **Vim keys**: motions, operators, counts, registers, macros, marks, text objects, block selection, `:s` with a
  live preview and `:g`. They are compared with Neovim key by key.
- **Projects**: `Space s p` goes to another repository or worktree in the same window, newest change first.
  `:` and "Close project" leaves the project and keeps its files for the next time.
- **Language servers**: completion, errors, definitions, references, rename, code actions and symbols. Nib finds
  the servers in the project, in Mason's folder and in `PATH`, and never downloads one.
- **Git**: change marks, blame after the line, staging by hunk, merge conflicts, file history and a commit graph.
- **Also built in**: search with a preview, a file tree, a terminal, a Markdown preview in your browser, format on
  save with the project's own formatter, and undo that survives a restart.

## Install

```
yay -S soroi-nib-bin
```

Debian and Ubuntu: `sudo apt install soroi-nib` from the Soroi apt repository. macOS:
`brew install soroistack/soroi-desktop/nib`. Text search needs ripgrep.

## Use

```
nib                 # the files of last time in this folder
nib --review        # the changes that are not committed
nib --review main   # the changes since main
nib src/main.rs:42  # a file at a line
git diff | nib -    # text from a pipe
```

Nib opens its own window and gives the shell back. As `$EDITOR` it waits for files of git and temporary files;
`nib --wait file` always waits. Nib becomes the app for Markdown, JSON and code files, unless you
already chose one (Tailor, Default apps).

| Keys                    | What they do                                      |
| ----------------------- | ------------------------------------------------- |
| `Space g v`             | Review the changes, and back to the files         |
| `Tab` `Shift Tab`       | Next and last file of the review                  |
| `]c` `[c`               | Next and last change                              |
| `Space r`               | The file is reviewed, go to the next one          |
| `Space a` `Space y`     | Comment for the agent, copy all comments          |
| `:` or `Ctrl Shift P`   | Find a command                                    |
| `Space s f` `Space s g` | Search files, search text                         |
| `Space s p`             | Open another project                              |
| `\`                     | File tree: `a` new, `r` rename, `d` trash, `?` all |
| `gd` `grr` `grn` `gra`  | Definition, references, rename, code actions      |
| `K`                     | Documentation                                     |
| `Space g s`             | Stage the hunk                                    |
| `Space t t`             | Terminal                                          |
| `Ctrl +` `Ctrl -`       | Bigger and smaller text                           |
| `Ctrl Q`                | Quit, like closing the window                     |

On a Mac, Cmd does what Ctrl does in the last rows.

## Settings

`~/.config/nib/settings` has one `name = value` per line. "Settings" in the `:` box opens it, with every
option written out. Nib reads it again when you save. "Send feedback" in the `:` box sends a bug or an idea.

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
