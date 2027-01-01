# Dispatch

Claude Code tasks on a small kanban board instead of a pile of chats. Each card moves by itself
and says in one line what it needs from you. Keyboard only.

![Dispatch board](docs/board.png)

- **Three columns**: Working, Needs you and Done. A task starts when you write it, like a chat in
  Claude Code, so there is no Todo. Claude moves the cards. "Needs you" puts
  the card that waited longest on top.
- **What it needs, in one line**: a permission ("Allow Bash: pnpm test?"), a question, or why
  it failed. Answer a permission on the board with `y`, `a` (always) or `d` (deny), or open the
  card and type what Claude should do instead.
- **Clean titles**: the first line of your message becomes the card title, and `e` renames it. No
  random chat titles.
- **Several Claude logins**: each task runs on one of your logins, like `claude` and `claudep`,
  and the top bar shows the use of each.
- **Like Claude Code, in a window**: the task view shows the transcript, the tools Claude uses and
  a reply box. `Enter` sends, `Shift+Enter` adds a line. `Ctrl+V` with an image on the clipboard adds it as
  `[Image #1]`, and Claude gets the picture with the message, like a paste in Claude Code. Links,
  also ones in backticks, open in the browser on a click. Previews show under the message that gave
  them, and each label line, like "Can close" or "Needs you", stays where that turn ended. Once your last message scrolls
  out of view, it stays pinned at the top of the chat, like in Claude Code; a click goes back to it.
  Under the title it shows the git worktrees the chat made or worked in, read from its transcript,
  or the folder it started in when it has none.
- **Skills**: type `/` at the start of a message to pick one of your skills or slash commands, with
  its description, like in Claude Code. `Tab` puts it in the box, `Enter` sends it (or puts it in the
  box when it takes arguments), `Esc` closes the list. Dispatch asks Claude Code for the list of the
  task's login and folder, without a model call.
- **Search**: `/` or `Ctrl+F` on the board opens a field at the top. The board then shows
  only the cards with these words in the title, ticket, folder, first message or chat. Archived ones
  show under Done. The best match is selected: `Enter` opens it, an archived task comes back to the
  board. The arrows go from the field to the cards, `Esc` closes the search.
- **Search in a chat**: `Ctrl+F` in the task view marks your words in that chat and goes to the newest match. `Enter` or
  `Up` goes to an older one, `Shift+Enter` or `Down` to a newer one, `Esc` closes the search.
- **Your subscription**: Dispatch runs the `claude` program, so it uses your own Claude Code
  login, settings, CLAUDE.md files, MCP servers and hooks. It needs no API key. The top bar
  shows how much of your 5-hour and 7-day limits you have used.
- **Previews**: Claude ends visible work with a named `preview:` link or screenshot. The card shows a
  preview tag, the task view shows the picture or link, and `p` (`Ctrl+P` in the task view)
  opens it. A command runs in a terminal, or directly when it starts an installed window app.
  Each worktree of the chat with changes is there too: as a diff against the default branch in Nib, or
  without Nib as a folder in your default code editor (Linux).
  With more than one thing to open you pick from a list: a Twofold review first, then the worktrees, then
  the rest. Each row says in plain words what it shows and how it opens. A number or `Enter` opens one.
- **Inbox**: other programs add cards by putting a task JSON file (the same form as in
  `tasks.json`, without `id`) in `~/.local/share/soroi-dispatch/inbox/`. With a `session` and an
  `account`, a reply goes on in that Claude Code session. `"start": true` sends the prompt at once.
- **Another chat**: tell Claude "make another chat for this". Claude writes a brief and runs
  `soroi-dispatch --spawn`, which adds a new card that starts at once in Claude's folder, on the
  same login. The current chat stays open, and both chats note the other's number.
- **Close from outside**: `soroi-dispatch --archive 12 13` archives cards and `--done 12` marks them
  done. A card that works or waits for a permission stays. The Soroi MCP has a tool for each.
- **Browser chat**: chats run in Code Mode, where Claude Code turns Claude in Chrome off. When a
  step needs a browser, Claude runs `soroi-dispatch --spawn --browser`: a new card with Chrome on
  and Code Mode off works on it in the background, and its result comes back to the first chat
  as a message.
- **Script rows**: the tool calls of one Code Mode script show as one row with a count per tool.
  The line under the reply box says when the chat is a browser chat.
- **Local**: tasks are saved in `~/.local/share/soroi-dispatch/tasks.json`. Nothing syncs.
- **Cleanup**: a card that stays in Done for 7 days (Settings: 1, 3, 7, 14 days or never) is
  cleaned up by Dispatch itself, with no Claude turn and no tokens. Every command a task runs
  inherits `DISPATCH_TASK=<id>`, so Dispatch finds the processes the task left running, also
  after `nohup` or `setsid`. It stops the ones that serve a port or run in the task's folders,
  removes the worktrees and branches the task made when origin's default
  branch has their work (also after a squash merge; uncommitted changes go to `git stash`), and
  deletes the /tmp files the task made. Rust build folders go too: whole ones under `~/.cache` that
  the task used and no open chat names, and in the worktrees of its repositories what Cargo has not
  used for 3 days. Then the card is deleted for good, without a question.
  What it cannot remove safely (unmerged work, a process it did not start) stays where it is and
  goes to the log. Only this task's own work that is on no remote, and that no other card names,
  moves the card to Needs you: `Ctrl+Enter` leaves the work and removes the card, a reply lets
  Claude handle it in a new short session.
  Each cleanup is logged in `~/.local/share/soroi-dispatch/cleanup.log`. `Shift+X` cleans up a
  card now.

## Keys

Each card action has one letter. On the board you press the letter. In the task view the cursor
is in the reply box, so you press `Ctrl` and the same letter; it works while you type. `Ctrl` and
the letter also work on the board.

| Board        | Task view    |                                                                 |
| ------------ | ------------ | --------------------------------------------------------------- |
| `c`          |              | Create a task                                                   |
| Arrows or `h j k l` |       | Move between cards                                              |
| `Enter`      | `Esc`        | Open the card, go back to the board                             |
| `Tab`        |              | Next card that needs you                                        |
| `/` or `Ctrl+F` |         | Search tasks, archived ones too                                 |
|              | `Ctrl+F`     | Search in the open chat                                         |
| `y` `a` `d`  | `y` `a` `d`  | Allow, always allow or deny a permission (task: box empty and not focused) |
| `s`          | `Ctrl+S`     | Start a card that has not started                               |
| `e`          | `Ctrl+E`     | Rename the card                                                 |
| `u`          | `Ctrl+U`     | Move the card to your other Claude login                        |
| `p`          | `Ctrl+P`     | Open the card's preview or worktree diff, from a list when there are several |
| `t`          | `Ctrl+T`     | Open a terminal in the chat's newest worktree, or in its start folder when it has none |
| `x`          | `Ctrl+X`     | Stop a running task; between turns, end its Claude Code process |
| `Delete`     | `Ctrl+Delete`| Archive the card (task: reply box empty)                        |
| `Shift+X`    |              | Clean up after the task, then delete the card                   |
| `k`          | `Ctrl+K`     | Stop the Claude Code background job that holds the card's session, go on here |
| `Ctrl+R`     | `Ctrl+R`     | Resume a turn that stopped early (usage limit, lost connection), with no message from you in the chat. On a done card whose issue is still open: check it again |
| `Ctrl+C`     | `Ctrl+C`     | Copy the card's title                                           |
| `Ctrl+Enter` | `Ctrl+Enter` | Mark the task done                                              |
| `m`          | `Ctrl+M`     | MCP servers                                                     |
| `v`          |              | Show the Done column as a live graph or as a list               |
| `Shift+U`    |              | Update Claude Code (`claude update`) when a new version is out  |
| `Shift+S`    |              | Stats: tasks done and token use per day                         |
| `,`          | `Ctrl+,`     | Settings                                                        |

In the task view, `Ctrl+C` and `Ctrl+X` copy and cut as usual when text is selected in the reply
box; with no selection they act on the card. A click on the title also copies it.
While Claude works, `Enter` queues your message for the next pause and `Alt+Enter` sends it now: it stops the turn,
and Claude reads every waiting message at once, like `Esc` with queued messages in Claude Code. `PgUp` and `PgDn` scroll the
transcript half a page, `Ctrl+PgUp` and `Ctrl+PgDn` go to its top and end. On the board they scroll the column of the
selected card the same way. In an empty reply box, `Up` shows the messages you sent
before, like in Claude Code; `Down` goes forward again and empties the box after the newest. `Esc`, or `Left` in an empty box, goes back to the board.
While Claude works, the end of the transcript shows what it does now and for how long.

The "Create task" form asks only for the message. The first line becomes the card title, and the task
starts in the start folder from Settings. Under the message the form shows your logins; `Tab` or
a click picks the one that runs the task. `Enter` starts the task and `Shift+Enter` adds a line.

A narrow window shows the board as one list. Up and
Down go on into the column below or above, and past the last card back to the first. On a wide
board they wrap inside the column. Working lists the oldest card first; Needs you and Done list
the newest first, so a card that just came in is on top. Cards keep their place while Claude
works: a column changes order only when a card comes in or goes out.

## Live graph

`v` on the board, or a click on Graph over the Done column, swaps the done cards for a live git graph.
Every open task is a branch that forks from main. Each tool call adds a row on top with a dot on its branch and
pushes the older rows down. Code Mode scripts in a row share one row that counts their calls up one by one, like
`12 tools  Bash 8 · Read 3 · Edit 1`, until Claude writes its next message. With no news the graph stands still. A file
that Claude changes with Edit or Write is a big dot, and reads, commands and the rest are small ones. A red ring
marks a call that failed. The branch of a chat ends when it waits for you for 5 minutes or has no news for an hour, and the
chat forks again when it goes on. A branch turns to a thin line in the color of the card when the
task waits for you, and it merges into main when you mark the task done. Sub-agents are branches of their task.
The gold dot is you: it sits on the selected card's branch. A click on a branch or a line of text selects the
card and a double click opens it.

## How it works

Each turn runs `claude -p` in the task's folder with stream-json input and output. Claude Code
asks for permissions on that stream, and Dispatch shows the question on the card until you answer.
Dispatch tells Claude to end each turn with one line, and that line picks the column and the label:

| Line            | Label        | Meaning                                                   |
| --------------- | ------------ | --------------------------------------------------------- |
| `can close:`    | Can close    | Nothing is left                                           |
| `not merged:`   | Not merged   | Built, but not on the default branch yet                  |
| `not released:` | Not released | On the default branch, the release or deploy is still open |
| `result:`       | Check        | Finished, but something else is open, like a draft to send |
| `needs input:`  | Needs you    | Claude waits for your answer                              |
| `failed:`       | Failed       | Claude cannot do the task                                 |

All of these put the card in Needs you. Done means the whole task is ready, and only you decide that:
`Ctrl+Enter`, on the board or in the task view, moves the card to Done. The label is what Claude found at the
end of its last turn. It does not change when another chat merges the work later.

A turn that only waits for a background command, like a `sleep` before a deploy check, keeps the
card in Working. Claude ends it with `waiting:`, or with no clear line while Dispatch sees a background
wait, and Claude Code goes on by itself when the command ends. The card moves with that next turn. A
line from the table always goes to Needs you, also when a server Claude started still runs.

Dispatch also asks Claude to add a `preview: [what it shows](URL, path or command)` line when there is something to look
at: the dev server page, the deployed page, or a PNG screenshot for a small visual change. It
points only at what already exists, so it needs no tool or skill of its own. Each task gets its
own screenshot folder in `~/.cache/soroi-dispatch/previews/`, and Claude may write there.

When Claude finds the issue a task belongs to (a Linear or GitHub id, from your message or a
branch name), it adds `ticket: KAA-50`, and the card shows the id. With "Set Soroi issues to Done" on in
Settings, marking a card done starts a short Haiku turn that reads the issue and what the chat says is
finished. It sets the Soroi issue to Done only when all of it is finished, or gives it the status you
asked for in the chat. Else the card shows what is left and cleanup leaves it alone. Dispatch looks at the
issue again each day and cleans up once it is Done. If the check fails, the card shows why in red and
Dispatch tries again after 6 hours. `Ctrl+R` checks at once, `Shift+X` cleans up anyway.

Each turn runs in a small runner process of its own (`soroi-dispatch --runner`), apart from the
window. Close Dispatch and the turn goes on; the next start shows what happened meanwhile. The
runner keeps its files in `~/.local/share/soroi-dispatch/runs/` while the turn runs.

Claude Code waits a minute after its last result, so a quick reply goes on in the same process.
It also stays while one of its background commands runs (a dev server, a wait before a deploy
check), because it goes on by itself when that command ends. After that the process ends, so a
task that waits for you uses no memory. A later reply starts `claude --resume <session>`, also
after a restart of Dispatch. Each new process waits for its MCP servers before the first request
(`MCP_CONNECTION_NONBLOCKING=0`), so the tool list stays the same and the resumed context is
read from the prompt cache instead of written to it again. A reply that comes while the old process is still ending waits for
it, so two Claude Code processes never work on one session. Stopping a working card stops the
turn like `Esc` in Claude Code; the session stays, the card waits for your reply, and messages
Claude has not read yet come back into the reply box. If Claude Code does not stop within 5
seconds, Dispatch ends the process. More presses of `x` while it stops do nothing. Between turns,
`x` ends the process and its background commands. `u` on a card whose process still runs ends it
too, and the next reply starts Claude Code on the other login.

Claude's text shows in Geist Mono, like Claude Code in a terminal, with its Markdown drawn: bold,
inline code, lists, quotes, tables, code blocks and links you can click.

## Claude logins

Dispatch runs on your Claude subscription. It removes `ANTHROPIC_API_KEY` and
`ANTHROPIC_AUTH_TOKEN` from each turn, and a card says so if a turn still bills an API key.

It finds your logins by itself: plain `claude`, every shell alias that sets `CLAUDE_CONFIG_DIR`
(`alias claudep='CLAUDE_CONFIG_DIR=$HOME/.claude-personal claude'` gives `claudep`), and other
`~/.claude-*` folders with a login. Settings gives each login a name of your own, like Work or
Personal, and the cards and the top bar show that name. Each task remembers its login. `u` (`Ctrl+U` in the task view) moves a task to the next
one; its session goes along, so the next reply goes on where it stopped. Dispatch never switches
logins by itself.

A login with Claude in Chrome on by default (`/chrome` in Claude Code) gets it in Dispatch too:
each turn on that login starts with `--chrome`, because `claude -p` ignores the setting otherwise.

The top bar shows every login's use like the claude-hud status line: the 5-hour and 7-day window,
the time left in the 5-hour window and the day and time the 7-day window starts over. Dispatch reads it with `claude -p /usage` at start and
every 5 minutes. That command sends no prompt and uses none of your limit. The task view shows the login, model and effort of the
last turn. When a login reaches its limit, the card says so and `u` moves the task.

A login box shows how many limit resets it holds (the ones `/limit-reset` uses) and the day the first one
ends. `/usage` leaves them out, so Dispatch asks claude.ai with the login token from `.credentials.json`
after each usage check. macOS keeps that token in the Keychain, so there the count stays hidden. `Shift+R`
opens the resets with what each one refills and when it expires, and any extra usage Claude Code announces
for the login.

Every hour Dispatch compares `claude --version` with the newest version on Claude Code's release channel
(`autoUpdatesChannel`, `latest` when unset). When a newer one is out, the top bar shows it and `Shift+U`
runs `claude update`. Running turns keep their version; new turns use the new one.

## Stats

`Shift+S` on the board opens Stats for today, 7 days, 30 days or all time (`Tab`, arrows or `1`-`4`).
It shows tasks done and started, the middle time from start to Done, token use and requests, a chart
per day for tasks and tokens, the tasks that used the most tokens, the models and the logins.

Tasks come from the board and from `history.jsonl`, which keeps a line per task when you mark it done
and when cleanup deletes its card. Cards deleted before that file existed come from `cleanup.log` and
are matched to their Claude Code session by title.

Tokens come from Claude Code's session logs (`<config dir>/projects/**/*.jsonl`) of every login on this
computer, split into Dispatch tasks, `claude` in a terminal, and other runs (`claude -p` scripts,
background jobs). Token use weighs each kind by its API price relative to fresh input: output 5x,
1-hour cache writes 2x, 5-minute cache writes 1.25x, cache reads 0.1x. The counts are saved in
`~/.cache/soroi-dispatch/tokens.json`, so a later open reads only new lines, and days stay counted
after Claude Code deletes old logs.

## MCP servers

`m` (`Ctrl+M` in the task view), or `/mcp` as a message, shows the MCP servers of a login, like `/mcp`
in Claude Code: each server's state (tools, needs sign-in, failed, off) and where it runs. From the board it shows the
default login in the start folder, from a task that task's login and folder. `Tab` goes to the next login.

| Key      | Does                                                                          |
| -------- | ----------------------------------------------------------------------------- |
| `Enter`  | Sign in (opens the sign-in page in the browser), or reconnect                 |
| `Space`  | Turn the server off or on for this folder, like `/mcp` does                   |
| `/`      | Search the servers by name or address (`Ctrl+F` too). `Tab` goes to the list, `Esc` closes the search |
| `o`      | Sign out of an HTTP server                                                    |
| `Delete` | Remove a server of your own config (press twice)                              |
| `a`      | Add a server to the login: a name, then a URL (`linear https://mcp.linear.app/mcp`) or a command (`files npx -y @scope/server`) |

Dispatch asks a `claude -p` process with no prompt, so the list uses none of your limit. Changes go
to Claude Code's own config, so the terminal sees them too. After a sign-in, Dispatch reconnects the
server in every open chat of that login, so the chat can use it at once. Other changes work from the next
Claude Code process on; a running one keeps the servers it started with. When a turn starts with a
server that needs sign-in or failed, the task header says so.

## Settings

`,` opens them in the app. They live in `~/.config/soroi-dispatch/settings`, one `key=value`
per line:

| Key               | Default  | Meaning                                                                                  |
| ----------------- | -------- | ---------------------------------------------------------------------------------------- |
| `theme`           | `system` | The color theme.                                                                         |
| `folder`          |          | The start folder of new tasks. Empty: your home folder.                                  |
| `account`         |          | The login new tasks use, by name, like `claudep`. Empty: the first one found.            |
| `accounts`        |          | Your logins as `name:dir` pairs, like `work:, me:~/.claude-me`. Empty: found by itself.  |
| `names`           |          | Your own names for the logins as `name:label` pairs, like `claude:Work`. Settings sets it. |
| `permission_mode` | `auto`   | `--permission-mode`: `auto`, `acceptEdits`, `manual`, `plan`, `dontAsk` or `bypassPermissions`. |
| `model`           |          | `--model` for each turn, like `opus`. Empty: Claude Code's default.                      |
| `effort`          |          | `--effort`: `low`, `medium`, `high`, `xhigh` or `max`. Empty: the login's own setting.   |
| `claude`          |          | The Claude Code program. Empty: `claude` on your PATH.                                   |
| `cleanup_days`    | `7`      | Days in Done before the cleanup: `0`, `1`, `3`, `7` or `14`. `0`: never.                  |
| `done_graph`      | `false`  | Shows the live graph in the Done column. `v` on the board sets it.                       |

## Run

```sh
scripts/install.sh soroi-dispatch   # from the repo root
soroi-dispatch                      # or: soroi-dispatch --demo, soroi-dispatch --list
```
