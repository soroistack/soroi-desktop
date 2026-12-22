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
- **Emoji Picker**: type `:` or `emoji`, then a name or keyword like `thumbs`, `heart` or `laugh`.
  Enter pastes the emoji into the app you came from, Ctrl+Enter only copies it. The ones you used
  last come first, and Beacon remembers your skin tone.
- **System**: Lock Screen, Suspend, Restart, Shut Down, Log Out. The last three ask first.
- **Web**: search Google for the query, or open it when it looks like a URL.
- **Themes**: Rosé Pine (main, moon, dawn), Catppuccin Mocha and Latte, Tokyo Night, Gruvbox
  Dark, Nord and Dracula. *System*, the default, follows your GTK theme, like Lookout.

On the first run, Beacon reads Vicinae's visit counts, so your usual apps rank first at once.

![Ask Claude](docs/claude.png)

![Clipboard History](docs/clipboard.png)

![Emoji Picker](docs/emoji.png)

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

`beacon --emoji` opens the emoji picker, so a key can make it an emoji keyboard:

```lua
hl.bind(mainMod .. " + " .. "period", hl.dsp.exec_cmd("beacon --emoji"))
```

The picker draws with the color emoji font of your system, like Noto Color Emoji. On Wayland, the
paste needs a compositor with the virtual keyboard protocol, like Hyprland or Sway. Without it, like
on GNOME, the emoji is only copied. Terminals paste with Ctrl+Shift+V, and Beacon can tell them
apart on Hyprland and X11 only. On X11, the paste needs `xdotool`.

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
| `←` `→`               | Select in the emoji grid                       |
| `Ctrl Enter`          | Copy the emoji without pasting it              |
| `Ctrl T`              | Next skin tone (emoji picker)                  |
| `Ctrl D`              | Delete the clipboard entry                     |
| `Ctrl Shift D`        | Clear the clipboard history                    |
| `Esc`                 | Stop an answer, go back, clear, then close     |

Beacon also closes when another window takes the focus.

## Settings

`~/.config/beacon/settings`, one `key=value` per line. Beacon writes it when you pick a theme
or a skin tone.

| Key                 | Default  | Meaning                                                    |
| ------------------- | -------- | ---------------------------------------------------------- |
| `theme`             | `system` | A theme key, see `beacon --help`                           |
| `emoji_tone`        | `default` | `light`, `medium-light`, `medium`, `medium-dark` or `dark` |
| `claude_binary`     | `claude` | The Claude Code CLI                                        |
| `claude_model`      | `haiku`  | `--model` for answers                                      |
| `claude_effort`     | `low`    | `--effort` for answers                                     |
| `claude_config_dir` | empty    | `CLAUDE_CONFIG_DIR` for Claude. Empty uses the environment |

Claude runs in your home folder with read-only tools (Read, Glob, Grep, WebFetch, WebSearch,
Bash) in plan mode, so it can look things up but cannot change files.

Launch counts live in `~/.local/state/beacon/usage`. The clipboard history lives in
`~/.local/state/beacon/clipboard`, readable only by you. It keeps the last 300 texts up to
256 KB each. The last used emojis live in `~/.local/state/beacon/emoji`.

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

## Develop

```
cargo run                                   # open it
cargo run -- --query "2^10"                 # start with a query
cargo run -- --stay                         # stay open when the focus moves
cargo test
```

`--screenshot <out.png>` with `--page chat|theme|confirm|clipboard|emoji` or `--actions` renders one frame to a
file and exits. The chat, clipboard and emoji pages then show made-up content.

## License

MIT. The emoji names and keywords have their own licenses, see `assets/emoji/LICENSE.txt`.
