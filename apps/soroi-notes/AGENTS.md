# AGENTS.md

Rules the code does not show. The app is local-first: every page lives in `store` (one JSON file per page in the data
folder) and works with no account. `sync` copies pages to and from Soroi Notes (`apps/notes` in the Soroi web repo,
~/Code/soroi) only while an account is connected in Settings. Never add a screen that needs an account first.

## Before you finish

Run `cargo fmt -p soroi-notes`, `cargo clippy -p soroi-notes --all-targets` (no warnings) and `cargo test -p soroi-notes`.
Commits and pushes follow the CLAUDE.md at the repository root.

## Structure

- Rust 2024, eframe/egui 0.37, painted widgets. `src/theme/` comes from Lookout and Earshot, so the apps look alike.
- One module per concern: `store` (pages on disk), `sync` (two-way sync), `api` (HTTP), `backend` (worker thread),
  `doc` (ProseMirror JSON and Markdown),
  `editor` (TextEdit, highlight, images), `views` (drawing). Plain functions and structs, no traits for one implementation.
- Views never call the network. They push an `Action`. `views/shell.rs` applies it.

## Data rules

- The doc format belongs to the web editor (TipTap StarterKit, TaskList, Image, pageLink). The app writes only what
  `doc::from_markdown` makes. A page opens for editing only when `doc::editable` returns Markdown.
  Never relax that check to open more pages. Add the missing format to both directions instead, with a test.
- `[[Title]]` resolves by title. The label falls back to the page id when the title is empty, missing or
  shared by another page, so the round trip stays exact.
- `page.text` and `page_link` are the server's job. The app sends only `title` and `doc`.
- Local ids differ from server ids. Docs on disk hold local page ids and `local:<file>` images. `sync::to_server` and
  `sync::from_server` translate them. Never write server ids into a local doc by hand.
- Sync never overwrites an edit: a page changed on both sides keeps the server version and gets a conflict copy.
- Image placeholders are `upload:<ticket>`. A page with an upload in progress does not save.

- `plan` (date, reminder, task) lives in the page file only. The server does not know it, so sync must keep it.
  Dayglass reads the same JSON in `apps/dayglass/src/notes.rs`. Change both together.
- One process owns the pages. Other programs change a page through `instance` (the socket), never in the file while
  Notes runs.

## Connecting Soroi

- Notes enables `@soroi/auth` tokens with the prefix `sn`. Only Notes accepts them.
- `/desktop` (web) makes the token. It needs a sign-in in the last 15 minutes, or the password.
- The browser brings only a one-time code to `http://127.0.0.1:<port>/callback`, with the state the app made. The app swaps
  the code and its PKCE verifier for the token at `POST /api/mobile/token`. The token never goes into an address.
- Disconnect deletes the token on the server with `POST /api/mobile/sign-out`.

## Screenshots

Use `scripts/shot.sh` only. It opens the window on a new headless Hyprland output and kills it if it shows
up on a real screen. Never open the app on the user's screens. Never test sign-in against production.
