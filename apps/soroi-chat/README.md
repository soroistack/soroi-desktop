# Chat

Your personal chats and the channels and direct messages of all your Soroi workspaces in a native window: Rust,
egui and the themes of the other Soroi Desktop apps. It shows the same chats as [Soroi Chat](https://chat.soroi.dev) on the web. The
chats live on the server, so Chat needs a Soroi account and a connection.

![Chat](../../site/src/assets/screenshots/chat.png)

- **Personal and workspaces**: one sign-in opens your personal chats and all your workspaces. The name at the top of
  the sidebar switches between them, and the number next to it counts what waits in the others.
- **Personal chats**: write to a person outside your workspaces with their e-mail address. They accept your request
  first. `R` on a message quotes it. You make groups and invite links in the browser.
- **Channels and people**: the sidebar has your channels and direct messages. A dot means new messages, a number
  counts mentions and direct messages. `Ctrl K` jumps to a channel or a person. All channels lists the ones to join.
- **Writing**: the same formatting as on the web: `**bold**`, `_italic_`, `~~strike~~`, `` `code` ``, code blocks,
  quotes, lists and `[links](https://…)`. `@` suggests people and `:` suggests emojis. `Enter` sends,
  `Shift Enter` starts a new line.
- **Reactions and threads**: the buttons on a message react, reply, copy, edit and delete. Your workspace's own
  emojis work too.
- **Files**: drop, paste or pick files up to 50 MB. A picture opens in the window, and GIFs move. Documents, texts, music and videos
  open in their own app when the content is what the name says. All other files go to Downloads and do not open.
- **Live**: messages, edits, reactions and unread counts change at once. A message you send without a connection
  goes out when it is back.
- **Drafts**: closing the app keeps your drafts and unsent messages in `~/.config/soroi-chat/`. The next start
  brings them back and sends what was not sent.
- **Fast**: only the messages on screen are laid out and drawn. Older ones load page by page when you scroll up.
- **Notifications**: for mentions and direct messages in every workspace, and for personal chats and requests. A click
  opens the chat. Turn them off in Settings.
- **Tray** (Linux): Chat stays in the tray when you close the window and starts there when you log in, so you still get
  notifications. The menu shows what waits in each workspace. Turn off **Run with the window closed** in Settings, or
  pick Quit to stop it until the next login. On macOS notifications come only while the window is open.

## Keyboard

`Ctrl /` lists every shortcut. On macOS `Cmd` replaces `Ctrl`.

| Keys                            | What they do                            |
| ------------------------------- | --------------------------------------- |
| `Ctrl K`, `Ctrl N`              | Jump to a chat, new chat                |
| `Alt Up`, `Alt Down`            | Previous, next chat                     |
| `Alt Shift Up`, `Alt Shift Down` | Previous, next unread chat             |
| `Up` in an empty field          | Pick a message                          |
| then `R`, `T`, `E`, `C`, `O`, `Del` | React, reply, edit, copy, open, delete  |
| `Page Up`, `Page Down`          | Scroll                                  |

## Soroi sign-in

**Connect to Soroi** listens on a random port of `127.0.0.1` and opens `<server>/desktop` in the browser. There you
confirm, and Soroi Chat makes an API token (`ch_…`) for your personal chats and all your workspaces, valid for 365 days. The browser
hands the app a one-time code, and the app swaps it for the token (PKCE). The token stays in
`~/.config/soroi-chat/account`, readable only by you. **Sign out** in Settings deletes the token on the server, and removes it, your drafts and the
saved pictures and files in `~/.cache/soroi-chat/` from this computer. Without a connection Chat asks you to revoke
the token on the Security page of your Soroi account.

The default server is `https://chat.soroi.dev`. Change it on the first screen, with `--server`, or with
`SOROI_CHAT_URL`. Local development: `http://chat.soroi.localhost:3205`.

## Build and run

In the repository root:

```
cargo run -p soroi-chat                   # your chats
cargo run -p soroi-chat -- --demo         # made-up chats in memory
scripts/install.sh soroi-chat             # binary, desktop file and icons for your user
```

## Tests

`cargo test -p soroi-chat` runs the text, emoji, API and sign-in tests, and the client against the demo chats. One
test needs a running server and a token. It writes to the channel `general` and removes its messages again:

```
SOROI_CHAT_TEST_URL=http://chat.soroi.localhost:3205 SOROI_CHAT_TEST_TOKEN=ch_… cargo test -p soroi-chat -- --ignored
```

The emoji pictures come from [Noto Emoji](https://github.com/googlefonts/noto-emoji) (Apache License 2.0).
