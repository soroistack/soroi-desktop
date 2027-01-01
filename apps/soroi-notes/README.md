# Notes

Pages, page links and images in a native window, with the look of Lookout: Rust, egui, Rosé Pine and the
other Lookout themes. Notes needs no account. It opens on your last page, or on a blank one the first
time, and saves every page on this computer. Connect a Soroi account in Settings to sync the pages with
Soroi Notes on the web and on your other computers.

- **Pages**: the sidebar lists your pages, newest first. `Ctrl N` starts a page.
- **Editor**: Markdown you can see. `#` headings, `-` and `1.` lists, `>` quotes, code blocks, `**bold**`,
  `*italic*`, `~~strike~~`, `<u>underline</u>`, `` `code` `` and `[links](https://…)`. `Ctrl B` and `Ctrl I` wrap the selection.
- **Dates, events and reminders**: `Add date` under the title (`Ctrl D`) sets a day, a time and an end. The page shows
  in the Dayglass calendar and in the bar. `Remind me` sends a desktop notification at the start, or 10 minutes,
  an hour or a day before. Reminders need Dayglass.
- **Tasks**: `Make it a task` (`Ctrl T`) gives the page a check mark. A task needs no date. The sidebar lists open
  tasks and coming events under Planned, overdue ones in red.
- **Title and text**: `Tab` or `Enter` goes from the title to the text. `Shift Tab` goes back. On an indented line
  `Shift Tab` moves the line out first.
- **Page links**: type `[[` to pick a page or create one. `Ctrl`+click follows a page link or a web link.
  The page shows the pages that link to it.
- **Images**: drop an image file on the page, paste one with `Ctrl V`, or use the image button
  (needs `zenity`). Images show inline.
- **Search**: `Ctrl K` finds titles and text.
- **Saves**: 0.7 s after you stop typing, at once with `Ctrl S`, and when you close the window.
- **Share**: with Soroi connected, the link button turns on a read-only web link and copies it.

## Where pages live

`~/.local/share/soroi-notes/` (on macOS `~/Library/Application Support/soroi-notes/`):

- `pages/<id>.json`: one file per page, with the title, the doc, the date and the task state.
- `files/`: images you added. `cache/`: images that came from Soroi.
- `sync.json`: the sync state. It is empty until you connect Soroi.

Notes runs once. A second start, `soroi-notes --open <id>` or `--done <id>` goes to the running window.

## Soroi sync

Dates, reminders and task states stay on this computer. Soroi Notes on the web does not store them yet.

Nothing leaves the computer until you press **Connect to Soroi** in Settings (the gear, bottom left).
The app then listens on a random port of `127.0.0.1` and opens `<server>/desktop`. There you confirm,
and Notes creates an API token (`sn_…`) for your current workspace, valid for 365 days. The browser hands
the app a one-time code, never the token. The app swaps the code for the token and keeps it in `~/.config/soroi-notes/account`, readable only by you.

Sync runs after each save and every minute:

- Pages made here go up. Pages from the workspace come down, so the first sync merges both sides.
- The server picks its own page ids. Each page here keeps its local id and remembers the server id.
  Links and image addresses are translated on the way up and down.
- A page changed here and on the server keeps both: the server version stays, and the edit made here
  becomes a new page, "<title> (conflict copy)".
- A delete travels both ways. A page edited here but deleted on the server goes back up.
- **Disconnect** deletes the token here and on the server, and keeps every page here. Connecting a different account or workspace
  later uploads every page to it as new.

The default server is `https://notes.soroi.dev`. Change it in Settings, with `--server`, or with
`SOROI_NOTES_URL`. Local development: `http://notes.soroi.localhost:3070`.

## Formatting the app cannot edit

The web editor and this app store the same ProseMirror JSON. The app edits it as Markdown and opens a page
for editing only when the doc converts to Markdown and back unchanged. A page with formatting the app does
not know opens read-only. The title still saves. So the app never drops
formatting it does not understand.

## Build and run

In the repository root:

```
cargo run -p soroi-notes                  # your pages on this computer
cargo run -p soroi-notes -- --demo        # made-up pages in memory
scripts/install.sh soroi-notes            # binary, desktop file and icons for your user
```

## Tests

`cargo test -p soroi-notes` runs the converter, parser, store, sync (against a fake server), sign-in callback and demo
tests. Three tests need a running server
and a token:

```
SOROI_NOTES_TEST_URL=http://notes.soroi.localhost:3070 SOROI_NOTES_TEST_TOKEN=sn_… cargo test -p soroi-notes -- --ignored
```

`scripts/shot.sh out.png --demo [--screen palette|links|settings|empty] [--theme <name>]` takes a
screenshot on a hidden Hyprland output.
