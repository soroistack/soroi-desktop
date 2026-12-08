# Beacon

A fast keyboard launcher for Linux, in the Lookout look. Type to find an app, a command or an
answer. It opens in about 60 ms and closes when you are done.

![Search](docs/search.png)

- **Applications**: every app from your `.desktop` files, with icons from your icon theme. The
  apps you open often and recently rank first. Ctrl+K shows the app's own actions, like
  "New Private Window".
- **Calculator**: type `2^10`, `sqrt(2)`, `20% of 150`, `50 + 10%` or `15:35 + 01:44`. Enter
  copies the result.
- **Ask Claude**: press Tab, or pick "Ask Claude", and the answer streams into the window. Ask
  follow-ups in the same field. Ctrl+T continues the chat in Claude Code in a terminal.
- **Clipboard History**: every text you copied, newest first, with a full preview. Type to
  filter, Enter copies it again. Copies that password managers mark as sensitive are not kept.
- **System**: Lock Screen, Suspend, Restart, Shut Down, Log Out. The last three ask first.
- **Shortcuts from your apps**: installed apps add their own commands, like "New Note",
  "Start Timer", "Connect to Wi-Fi", "Screenshot Area" or `update <app>`. Type a shortcut's word
  and its argument, like `wifi home` or `update mailroom`. See
  [Add shortcuts from your app](#add-shortcuts-from-your-app).
- **Web**: search Google for the query, or open it when it looks like a URL.
- **Themes**: Rosé Pine (main, moon, dawn), Catppuccin Mocha and Latte, Tokyo Night, Gruvbox
  Dark, Nord and Dracula. *System*, the default, follows your GTK theme, like Lookout.

On the first run, Beacon reads Vicinae's visit counts, so your usual apps rank first at once.

![Ask Claude](docs/claude.png)

![Clipboard History](docs/clipboard.png)

## Install

```
yay -S soroi-beacon-bin    # prebuilt
yay -S soroi-beacon        # builds from source
```

Or from source, in the repository root:

```
scripts/install.sh beacon
```

It builds a release binary into `~/.local/bin/beacon`, and installs the desktop file and the
icons. Run `beacon` again while it is open to close it, so one key toggles it.

### Hyprland

Beacon has a fixed size, so Hyprland floats and centers it without rules. These lines in
`~/.config/hypr/hyprland.lua` bind it to Super+Space and keep it above other windows:

```lua
hl.bind(mainMod .. " + " .. "space", hl.dsp.exec_cmd("beacon"))

hl.window_rule({
  name = "beacon",
  match = { class = "^(beacon)$" },
  pin = true,
  stay_focused = true,
  dim_around = true,
})
```

The clipboard history needs a watcher that records copies while Beacon is closed. It uses
`wl-paste` from wl-clipboard. Start it at login, and bind a key that opens the history:

```lua
hl.on("hyprland.start", function()
  hl.exec_cmd("beacon --clipboard-watch")
end)

hl.bind(mainMod .. " + " .. "V", hl.dsp.exec_cmd("beacon --clipboard"))
```

`beacon --ask "question"` opens straight into a Claude chat, if you want a key for that too.

## Keys

| Key                   | Action                                         |
| --------------------- | ---------------------------------------------- |
| type                  | Search                                         |
| `↑` `↓`, `Ctrl N` `P` | Select                                         |
| `Enter`               | Run the selected item, or send a chat message  |
| `Ctrl K`              | All actions of the selected item               |
| `Tab`                 | Ask Claude the query                           |
| `Ctrl Shift C`        | Copy the last answer (chat)                    |
| `Ctrl T`              | Continue the chat in a terminal                |
| `Ctrl D`              | Delete the clipboard entry                     |
| `Ctrl Shift D`        | Clear the clipboard history                    |
| `Esc`                 | Stop an answer, go back, clear, then close     |

Beacon also closes when another window takes the focus.

## Settings

`~/.config/beacon/settings`, one `key=value` per line. Beacon writes it when you pick a theme.

| Key                 | Default  | Meaning                                                    |
| ------------------- | -------- | ---------------------------------------------------------- |
| `theme`             | `system` | A theme key, see `beacon --help`                           |
| `claude_binary`     | `claude` | The Claude Code CLI                                        |
| `claude_model`      | `haiku`  | `--model` for answers                                      |
| `claude_effort`     | `low`    | `--effort` for answers                                     |
| `claude_config_dir` | empty    | `CLAUDE_CONFIG_DIR` for Claude. Empty uses the environment |

Claude runs in your home folder with read-only tools (Read, Glob, Grep, WebFetch, WebSearch,
Bash) in plan mode, so it can look things up but cannot change files.

Launch counts live in `~/.local/state/beacon/usage`. The clipboard history lives in
`~/.local/state/beacon/clipboard`, readable only by you. It keeps the last 300 texts up to
256 KB each.

## Add shortcuts from your app

Any app can add commands to Beacon with one file, `<app>.shortcuts`. No change in Beacon is
needed. Beacon reads these folders when it opens, and the first file with a given name wins:

| Folder                                      | For                                        |
| ------------------------------------------- | ------------------------------------------ |
| `~/.local/share/beacon/shortcuts/`          | Your own files and `scripts/install.sh`    |
| `/usr/share/beacon/shortcuts/`              | Packages (AUR, deb), and the other `XDG_DATA_DIRS` |
| `$(brew --prefix)/share/beacon/shortcuts/`  | Homebrew, on macOS and Linux               |

On macOS the user folder is `~/Library/Application Support/beacon/shortcuts/`. The package
that installs the file removes it with the app, so the shortcuts go too. Beacon also hides a
shortcut when its program is not on `PATH`.

The file looks like a `.desktop` file, with one group per shortcut:

```ini
[Shortcut new]
Name=New Note
Comment=Notes
Keywords=page;write;memo
Icon=soroi-notes
Exec=soroi-notes --new

[Shortcut update]
Name=Update an App
Comment=Upkeep
Icon=upkeep
Prefix=update;upgrade
Title=Update %s
Suggest=upkeep --apps
Exec=upkeep --update %s
```

| Key             | Meaning                                                                                       |
| --------------- | --------------------------------------------------------------------------------------------- |
| `[Shortcut id]` | Starts a shortcut. The id is unique in the file. Beacon counts launches by `<file>:<id>`.     |
| `Name`          | Needed. The title in the list.                                                                |
| `Exec`          | Needed. The command. Quoting as in `.desktop` files. No shell runs it: use `sh -c "..."` for one. |
| `Comment`       | The subtitle, like your app's name.                                                           |
| `Keywords`      | More words that find it, split by `;`.                                                        |
| `Icon`          | An icon name from the icon theme, or a file path.                                             |
| `TryExec`       | The program that must be installed. Default: the first word of `Exec`.                        |
| `Prefix`        | Words that take an argument, split by `;`. `wifi home` runs `Exec` with `%s` = `home`.        |
| `Title`         | The title of an item with an argument. `%s` is the argument. Default: `Name "%s"`.           |
| `Suggest`       | A command that prints the choices for the argument. See below.                                |
| `FreeText`      | `true` also offers the typed text when `Suggest` is set. Without `Suggest` it is always on.   |
| `Confirm`       | A question. Beacon asks it before it runs the command. `%s` is the argument.                  |
| `ConfirmBody`   | More text under the question.                                                                 |
| `ConfirmButton` | The button's label. Default: `Name`.                                                          |

`%s` in `Exec` is the argument as one word, even with spaces in it. `%%` is a `%`.

A shortcut with `Prefix` shows in the list by its `Name`. Enter types the prefix, so the next
keys type the argument. When the query starts with a prefix and a space, Beacon lists the
shortcut's items above the other results.

`Suggest` runs once per Beacon window, the first time its prefix is typed, in the background.
Beacon stops it after 3 seconds. Typing then filters its choices in Beacon, so no command runs
per key. It prints one choice per line, with fields split by tabs:

```
value<TAB>title<TAB>subtitle<TAB>icon
```

Only the value is needed. `Exec` gets the value, the list shows the title. For example,
`upkeep --apps` prints `soroi-mailroom-bin	Mailroom	soroi-mailroom-bin, with Upkeep	mailroom`.

To ship the file:

- AUR: `install -Dm644 <app>.shortcuts "$pkgdir/usr/share/beacon/shortcuts/<app>.shortcuts"`
- deb: put it in `/usr/share/beacon/shortcuts/`.
- Homebrew: `(share/"beacon/shortcuts").install "<app>.shortcuts"`

In this repo, `apps/<app>/assets/<app>.shortcuts` is enough: the release scripts,
`scripts/install.sh` and the PKGBUILDs pick it up.

## Add a feature

Each feature is a folder or file in `src/features/` that turns its data into `Item`s
(`src/items.rs`). An item has a title, an icon, a kind label and a list of actions. The first
action runs on Enter, and Ctrl+K lists all of them. An action's `Run` says what happens:
launch, copy, open a URL, run a command, ask first, ask Claude or open a page.

1. Write `src/features/<name>.rs` with a function that returns `Vec<Item>`. Use
   `system.rs` as the example for fixed commands and `calc.rs` or `web.rs` for items that
   depend on the query.
2. Add `pub mod <name>;` to `src/features/mod.rs`.
3. Fixed items: add them in `preload()` in `src/app.rs`. Query items: add them in
   `App::rebuild()`, in the section where they belong.
4. A feature with its own screen, like Ask Claude or Themes, adds a `View` variant in
   `src/app.rs` and draws it in `App::page()`.

A standalone app with a `.desktop` file shows up by itself. Lookout, for example, needs no code.
Commands of another app belong in its own shortcuts file, not in Beacon.

## Develop

```
cargo run                                   # open it
cargo run -- --query "2^10"                 # start with a query
cargo run -- --stay                         # stay open when the focus moves
cargo test
```

`--screenshot <out.png>` with `--page chat|theme|confirm|clipboard` or `--actions` renders one frame to a
file and exits. The chat and clipboard pages then show made-up content.

## License

MIT
