# Secrets

A password manager for logins, API keys, env files and notes. Everything is encrypted on this
computer before it is saved. It works without an account. It fills only when you ask: a shortcut,
the browser button or the browser menu. It never fills or submits on its own.

![An item](docs/item.png)

- **Create a vault**: pick a master password. Secrets makes a secret key and a recovery code and
  saves them in a recovery kit PDF. Print it or keep it offline. You need the master password and
  the secret key to open the vault on a new computer or from a backup.
- **Unlock**: type the master password. When you quit the app while it is unlocked, one click
  opens it again until the next restart (at most 14 days). Locking (Ctrl+L, the lock button or
  the idle timer) forgets that, so the next unlock needs the master password. The unlock key is
  kept in the kernel keyring (Linux) or the login keychain (macOS), never on disk.
- **Items**: logins (websites, username, password, one-time code), API keys, env files and notes.
  Search with Ctrl+F. Every save is a version: open History to see and restore an older one.
  Deleted items stay in Trash for 30 days.
- **2FA codes**: a login can hold a 2FA code. Paste the setup key or `otpauth://` link, or press the
  scan button to read the QR code on screen (grim on Wayland, screencapture on macOS). The item shows
  the code with the seconds left; click it to copy. "Import 2FA codes" in the sidebar reads a Google
  Authenticator export QR code on screen and puts each code on the matching login, or on a new one.
  Exports from 1Password, Bitwarden and Aegis are imported on secrets.soroi.dev and sync here.
- **Fill in the browser**: press Ctrl+Shift+L, the toolbar button or "Fill with Secrets" in the
  page menu. The picker is the Secrets window, and it shows the page's origin. Only items saved for
  exactly that origin are offered. Each press fills the next step: username, then password, then
  the one-time code. When the page has no code field the extension finds, it copies the code
  instead. Nothing is submitted for you. "Save this login" and "Generate" save the item
  before they fill it, so a failed fill never loses a password.
- **Fill in other windows**: the same shortcut in a terminal or another app opens the picker and
  types the next step into that window.
- **Commands**: `soroi-secrets run -- <command>` fills `secret://` values from `.env` after you
  approve the command. Output that shows a secret prints `***`, also when it is base64, base64url,
  URL-encoded or hex.
- **Sync with Soroi** (optional): Settings > Soroi > Connect, or "Sign in with Soroi" on the first
  screen. Items sync with the web app and your other computers. Soroi gets only encrypted data.
  On a new computer you sign in with the secret key and master password. Items made here before
  you connected move into your Personal vault (a backup file of them is saved first). When two
  computers change the same item, each changed field is kept.
- **AI agents**: while Secrets is open, unlocked and connected, your agent can use the Soroi MCP
  tools: find items (names and `secret://` references, never values) and change items. Moving to
  the trash and undoing an agent's changes open a window that asks you first.
- **Backups**: one encrypted backup file a day, the newest 30 kept. `soroi-secrets backup open
  <file>` reads one without the app or a server.

![The fill picker](docs/fill.png)

## Use

```
soroi-secrets                      # open Secrets
soroi-secrets run -- npm run dev   # start a command with the secrets from .env
soroi-secrets fill                 # the fill shortcut for windows that are not a browser
soroi-secrets browsers             # connect the installed browsers (native messaging)
soroi-secrets backup open <file>   # print a plain export of a backup file
```

| Key           | Does                         |
| ------------- | ---------------------------- |
| Ctrl+F        | Search                       |
| Ctrl+N        | New item                     |
| Ctrl+S, Esc   | Save, cancel the edit        |
| Ctrl+L        | Lock                         |
| Ctrl+Shift+L  | Fill (browser and other windows) |

### Browser extension

1. In Secrets, open Settings > Browsers and press Connect browsers (or run `soroi-secrets browsers`).
2. Load the extension: Chrome, Chromium, Brave, Edge and Vivaldi: `chrome://extensions`, Developer
   mode, Load unpacked, pick `extension/chrome`. Firefox: `about:debugging`, Load Temporary Add-on,
   pick `extension/firefox/manifest.json`. Settings shows the folder.

The extension asks for `activeTab` only. It reads a page only when you press fill. See
`extension/PROTOCOL.md` for the messages.

### Fill shortcut outside the browser

Settings > Fill shortcut adds this line to `~/.config/hypr/hyprland.lua`:

```lua
hl.bind("CTRL + SHIFT + L", hl.dsp.exec_cmd("soroi-secrets fill"), { non_consuming = true })
```

`non_consuming` lets the browser get the same key. In a browser, `soroi-secrets fill` does nothing
and the extension fills. Other desktops: bind `soroi-secrets fill` to the same key. Wayland typing
uses the virtual keyboard protocol (Hyprland, Sway, niri). X11 uses `xdotool`.

### Commands

```
# .env
DATABASE_URL=secret://Personal/Staging Postgres/password
STRIPE_KEY=secret://Personal/Stripe test key
ACME=secret://Personal/acme-api .env  # an env file item sets every variable in it
```

`secret://<vault>/<item>/<field>`. The field defaults to `password`, or to every variable for an
env file item. `--vault Work` fills `secret:///<item>` from that vault. The approval window can
remember the command for this folder. A changed `.env` that asks for other secrets asks again.

![Run approval](docs/run.png)

## Files

- `~/.local/share/soroi-secrets/account.json`: the encrypted keys of the account.
- `~/.local/share/soroi-secrets/vault.json`: the encrypted items, versions and trash.
- `~/.local/share/soroi-secrets/backups/`: daily backup files.
- `~/.config/soroi-secrets/settings`: theme, lock time, clipboard time, backups.
- `~/.config/soroi-secrets/run-allowed`: commands that may use secrets without asking.
- `~/.config/soroi-secrets/connection`: the Soroi API token and this computer's device id (mode 600).

The encryption follows `packages/secrets-crypto/SPEC.md` in the Soroi web repo. The Rust side is
`crates/secrets-crypto`, tested against the web app's test vectors.

## Develop

```
cargo run -p soroi-secrets -- --demo     # a made-up vault in a temp folder, for screenshots
cargo test -p soroi-secrets -p soroi-secrets-crypto
extension/build.sh                       # extension/dist/chrome and extension/dist/firefox
```

`SOROI_SECRETS_SERVER` points Connect at a local Secrets web app. The live tests run against one:
`SOROI_SECRETS_LIVE=<dir> SOROI_SECRETS_LIVE_MCP=<cmd> cargo test -p soroi-secrets live -- --ignored`,
where `<dir>` holds two connection files (`conn-a`, `conn-b`) of a test user and `<cmd> <tool> <json>`
calls one MCP tool.

`extension/test/login.html` is a local login page for fill tests. Never test fill or typing on
real accounts.

Environment overrides for tests: `SOROI_SECRETS_HOME` (store), `SOROI_SECRETS_CONFIG`,
`SOROI_SECRETS_SOCKET`, `SOROI_SECRETS_NO_KEYRING=1`, `SOROI_SECRETS_EXTENSION`.
