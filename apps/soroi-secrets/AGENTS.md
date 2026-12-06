# AGENTS.md

Rules the code does not show. Secrets is an end-to-end encrypted password manager. It is local-first: the
vault works with no account. Sync with Soroi Secrets (`apps/secrets` in the Soroi web repo, ~/Code/soroi) uses
the `e2e.*` API and is optional.

## Before you finish

Run `cargo fmt -p soroi-secrets -p soroi-secrets-crypto`, `cargo clippy -p soroi-secrets -p soroi-secrets-crypto
--all-targets -- -D warnings` and `cargo test -p soroi-secrets -p soroi-secrets-crypto`. Commits and pushes follow
the CLAUDE.md at the repository root.

## Crypto

- The format belongs to `packages/secrets-crypto/SPEC.md` in the web repo. `crates/secrets-crypto` follows it
  byte for byte and passes `tests/test-vectors.json`, a copy of the web file. Never change the format here. If
  the spec does not work, tell the owner.
- Item boxes use the context `item:<vault>:<item>:<version>`. Agent writes arrive as `s1.` sealed boxes and are
  resealed as `x1.` on open (`vault::open_items`).
- Secrets stay in `Zeroizing` buffers. Never log a value, a key or a request line.

## Safety rules

- Fill only on a user action: shortcut, toolbar button, menu or the picker. Never auto-fill, never submit,
  never press Enter.
- Fill matches the exact origin (`model::origin`). No subdomain or eTLD+1 matching.
- The picker is the app's own window and shows the origin the extension sent.
- "Save this login" and "Generate" write the item before the fill.
- A fill token works once and only for its item (`requests`). Same-user processes can read the socket, so the
  token is defense in depth, not a boundary.
- Never test fill or auto-type on real accounts. Use `extension/test/login.html`.

## Sync and relay

- Network calls run on worker threads (`cloud`, `relay`). Crypto and the local copy stay on the UI thread.
- Each local version goes up on its own, so the server history matches. A conflict merges per field
  (`sync::merge`); when both sides changed a field, the newer change wins.
- The account id is the Soroi user id. A local-only account gets the user id on its first upload, which
  makes a new recovery code (the id is part of the recovery key). Show the new kit.
- A local-only account that signs in to an existing server account writes a `before-connect-*.json` backup
  first and builds the new copy in `joining/` before it replaces the files.
- The relay answers agents only while the app is open, unlocked and connected, never from `--serve`. It
  sends no field value. Trash and undo wait for the approval window. Pushes for a request carry its
  `relayRequestId`, so the server records the agent as the source.
- Never test with the owner's real Soroi account. Use a local web app with a test user.

## Structure

- Rust 2024, eframe/egui 0.37, painted widgets. `src/theme/` follows the other Soroi Desktop apps. No borders.
- `vault` (session, keys, items), `store` (files), `keystore` (quick unlock), `ipc` (socket), `requests`
  (answers without a window), `nativehost` (browser messages), `autotype`, `run` + `mask` + `refs`, `backup`, `kit`,
  `api` (tRPC client), `sync` (pull, push, merge, keys), `cloud` (sync loop), `connect` + `signin` (Soroi
  sign-in), `relay` (MCP requests from agents).
- One process owns the vault. Other calls (`run`, `fill`, the native host) talk to it over the socket. When none
  runs, they start `soroi-secrets --serve`, which answers fast requests and opens a window only when needed.
