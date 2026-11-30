# Soroi Notes desktop

Soroi Notes in a native window. The same pages, links and images as the web app, in your workspace, with
the look of Lookout: Rust, egui, Rosé Pine and the other Lookout themes.

- **Pages**: the sidebar lists the workspace's pages, newest first. `Ctrl N` starts a page.
- **Editor**: Markdown you can see. `#` headings, `-` and `1.` lists, `>` quotes, code blocks, `**bold**`,
  `*italic*`, `~~strike~~`, `<u>underline</u>`, `` `code` `` and `[links](https://…)`. `Ctrl B` and `Ctrl I` wrap the selection.
- **Page links**: type `[[` to pick a page or create one. `Ctrl`+click follows a page link or a web link.
  The page shows the pages that link to it.
- **Images**: drop an image file on the page, paste one with `Ctrl V`, or use the image button
  (needs `zenity`). Images show inline.
- **Search**: `Ctrl K` finds titles at once and full text from the server.
- **Share**: the link button turns on a read-only link and copies it.
- **Saves**: 0.7 s after you stop typing, at once with `Ctrl S`, and when you close the window.
  The page list reloads every 30 s, so web edits show up.

## Sign in

The app signs in through the browser. It listens on a random port of `127.0.0.1` and opens
`<server>/desktop`. There you confirm, and Notes creates an API token (`sn_…`) for your current workspace,
valid for 365 days. The browser hands it back to the app. The token is stored in
`~/.config/soroi-notes/account`, readable only by you. Sign out deletes the file. The token itself stays
valid until it expires or is revoked.

The default server is `https://notes.soroi.dev`. Change it on the sign-in screen, with `--server`, or with
`SOROI_NOTES_URL`. Local development: `http://notes.soroi.localhost:3070`.

## Formatting the app cannot edit

The web editor and this app store the same ProseMirror JSON. The app edits it as Markdown and opens a page
for editing only when the doc converts to Markdown and back unchanged. A page with formatting the app does
not know opens read-only, with a link to the web. The title still saves. So the app never drops
formatting it does not understand.

## Build and run

In the repository root:

```
cargo run -p soroi-notes                  # sign in
cargo run -p soroi-notes -- --demo        # made-up pages, no server
scripts/install.sh soroi-notes            # binary, desktop file and icons for your user
```

## Tests

`cargo test -p soroi-notes` runs the converter, parser, sign-in callback and demo tests. Two tests need a running server
and a token:

```
SOROI_NOTES_TEST_URL=http://notes.soroi.localhost:3070 SOROI_NOTES_TEST_TOKEN=sn_… cargo test -p soroi-notes -- --ignored
```

`scripts/shot.sh out.png --demo [--screen palette|links|signin|empty] [--theme <name>]` takes a
screenshot on a hidden Hyprland output.
