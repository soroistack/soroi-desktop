# AGENTS.md

Rules the code does not show. The app is a native client of Soroi Notes (`apps/notes` in the Soroi web repo, ~/Code/soroi). It has no data of
its own: every page, link and image lives on the Notes server.

## Before you finish

Run `cargo fmt -p soroi-notes`, `cargo clippy -p soroi-notes --all-targets` (no warnings) and `cargo test -p soroi-notes`.
Commits and pushes follow the CLAUDE.md at the repository root.

## Structure

- Rust 2024, eframe/egui 0.37, painted widgets. `src/theme/` comes from Lookout and Earshot, so the apps look alike.
- One module per concern: `api` (HTTP), `backend` (worker thread), `doc` (ProseMirror JSON and Markdown),
  `editor` (TextEdit, highlight, images), `views` (drawing). Plain functions and structs, no traits for one implementation.
- Views never call the network. They push an `Action`. `views/shell.rs` applies it.

## Data rules

- The doc format belongs to the web editor (TipTap StarterKit, Image, pageLink). The app writes only what
  `doc::from_markdown` makes. A page opens for editing only when `doc::editable` returns Markdown.
  Never relax that check to open more pages. Add the missing format to both directions instead, with a test.
- `[[Title]]` resolves by title. The label falls back to the page id when the title is empty, missing or
  shared by another page, so the round trip stays exact.
- `page.text` and `page_link` are the server's job. The app sends only `title` and `doc`.
- Image placeholders are `upload:<ticket>`. A page with an upload in progress does not save.

## Sign-in

- Notes enables `@soroi/auth` tokens with the prefix `sn`. Only Notes accepts them.
- `/desktop` (web) makes the token. It needs a sign-in in the last 15 minutes, or the password.
- The token goes only to `http://127.0.0.1:<port>/callback`, with the state the app made.

## Screenshots

Use `scripts/shot.sh` only. It opens the window on a new headless Hyprland output and kills it if it shows
up on a real screen. Never open the app on the user's screens. Never test sign-in against production.
