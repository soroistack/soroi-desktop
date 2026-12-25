# Bough

A git graph: branches as coloured lanes, commits with their diffs, staging, and the everyday git
actions. A small, keyboard-first take on GitKraken, with no account.

![Bough shows the graph of a repository](docs/graph.png)

- **Graph**: every branch, tag and stash on smooth coloured lanes. The checked-out branch always
  keeps the left lane. Commits load in pages, so a long history opens at once.
- **Commit**: message, author, date, parents and the changed files. Enter opens the diffs.
- **Uncommitted changes** sit on top of the graph. Stage whole files or single hunks, write the
  message and commit.
- **Actions**: check out, new branch, fetch, pull, push, merge, rebase, cherry-pick and stash.
  Conflicts show in their own list, with Continue and Go back.
- **Asks first**: merge, rebase, cherry-pick and everything that can lose work say what will
  happen before they run. A push that replaces commits on the remote names them, and stops when
  someone pushed in the meantime (`--force-with-lease`).
- **Search** by message, author or hash in the whole history.
- **Your git**: Bough runs the `git` on your computer, so your config, hooks, SSH keys and
  credential helpers work as in a terminal. Changes from a terminal show up by themselves.

## Install

```
yay -S soroi-bough-bin
```

Debian and Ubuntu: `sudo apt install soroi-bough` from the Soroi apt repository. macOS:
`brew install soroistack/soroi-desktop/bough`. It needs git 2.30 or newer.

`bough` opens the repository you are in, `bough <folder>` another one. Without either it opens the
last one. You can also drop a folder on the window.

## Keys

? or F1 shows all shortcuts in the app.

| Key            | Does                                    |
| -------------- | --------------------------------------- |
| Up, Down, J, K | Next or previous commit, or file        |
| PgUp, PgDn     | One page                                |
| Home, End      | First, last                             |
| Enter, Right   | Into the files of the commit            |
| Esc, Left      | Back to the graph                       |
| G              | The checked-out commit                  |
| W              | Uncommitted changes                     |
| /, Ctrl F      | Search. Enter goes to the next hit      |
| Space          | Stages or unstages the file             |
| H              | Stages or unstages the hunk             |
| N, Shift N     | Next, previous hunk                     |
| A, Shift A     | Stages all, unstages all                |
| C              | Writes the commit message               |
| Ctrl Enter     | Commits                                 |
| O              | Checks out a branch                     |
| B              | New branch at the selected commit       |
| M, R           | Merges, rebases                         |
| Y              | Cherry-picks the selected commit        |
| S              | Stashes the changes                     |
| F, P, Shift P  | Fetches, pulls, pushes                  |
| Ctrl C         | Copies the commit hash                  |
| Ctrl O         | Opens another repository                |

A right click on a commit, or the button next to its message, shows what it can do.

## Files

- `~/.config/bough/settings`: one `key=value` per line.

  | Key             | Default  | Meaning                                            |
  | --------------- | -------- | -------------------------------------------------- |
  | `theme`         | `system` | Color theme                                        |
  | `crash_reports` | `true`   | Sends a report to Soroi Errors after a crash       |
  | `recent`        |          | A repository you opened, one line each, newest first |

## Develop

```
cargo run -p bough -- --demo          # a made-up repository in a temp folder, every button works
cargo run -p bough -- ~/Code/project
cargo test -p bough
```
