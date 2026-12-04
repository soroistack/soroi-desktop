# Dispatch

Claude Code tasks on a small kanban board instead of a pile of chats. Each card moves by itself
and says in one line what it needs from you. Keyboard only.

![Dispatch board](docs/board.png)

- **Four columns**: Todo, Working, Needs you and Done. Claude moves the cards. "Needs you" puts
  the card that waited longest on top.
- **What it needs, in one line**: a permission ("Allow Bash: pnpm test?"), a question, or why
  it failed. Answer a permission on the board with `y`, `a` (always) or `d` (deny), or open the
  card and type what Claude should do instead.
- **Your titles**: you name each task when you make it. No random chat titles.
- **Like Claude Code, in a window**: the task view shows the transcript, the tools Claude uses and
  a reply box. `Enter` sends, `Shift+Enter` adds a line.
- **Your subscription**: Dispatch runs the `claude` program, so it uses your own Claude Code
  login, settings, CLAUDE.md files, MCP servers and hooks. It needs no API key. The top bar
  shows how much of your 5-hour and 7-day limits you have used.
- **Local**: tasks are saved in `~/.local/share/soroi-dispatch/tasks.json`. Nothing syncs.
- **Notifications**: when a card moves to Needs you or Done while the window is in the
  background, Dispatch sends a desktop notification (`notify-send`, Linux only).

## Keys

| Board                 |                                          |
| --------------------- | ---------------------------------------- |
| `n`                   | New task                                 |
| Arrows or `h j k l`   | Move between cards                       |
| `Enter`               | Open the card                            |
| `Tab`                 | Next card that needs you                 |
| `y` `a` `d`           | Allow, always allow or deny a permission |
| `s`                   | Start a Todo card                        |
| `x`                   | Stop a running task, or archive the card |
| `Shift` + arrows      | Move a card to another column            |
| `t`                   | Next theme                               |

In the task view, `Esc` goes back to the board, `Tab` opens the next card that needs you, and
`r` puts the cursor in the reply box. In the "New task" form, `Enter` starts the task, `Ctrl+S`
saves it to Todo, `Tab` goes to the next field and `Up`/`Down` in the folder field pick a recent
folder.

## How it works

Each turn runs `claude -p` in the task's folder with stream-json input and output. Claude Code
asks for permissions on that stream, and Dispatch shows the question on the card until you answer.
Dispatch tells Claude to end each turn with one line: `result:`, `needs input:` or `failed:`.
That line picks the column.

The process ends with the turn, so a task that waits for you uses no memory. A reply starts
`claude --resume <session>`, also after a restart of Dispatch. `x` on a working card stops the
turn like `Esc` in Claude Code; the session stays.

## Settings

`~/.config/soroi-dispatch/settings`, one `key=value` per line:

| Key               | Default  | Meaning                                                                 |
| ----------------- | -------- | ----------------------------------------------------------------------- |
| `theme`           | `system` | The color theme. `t` changes it.                                        |
| `claude`          |          | The Claude Code program. Empty: `claude` on your PATH.                  |
| `model`           |          | `--model` for each turn, like `opus`. Empty: Claude Code's default.     |
| `permission_mode` |          | `--permission-mode`, like `acceptEdits`. Empty: your Claude Code mode.  |
| `folder`          |          | The folder of the first task. Later tasks start in the last one used.   |

## Run

```sh
scripts/install.sh soroi-dispatch   # from the repo root
soroi-dispatch                      # or: soroi-dispatch --demo, soroi-dispatch --list
```
