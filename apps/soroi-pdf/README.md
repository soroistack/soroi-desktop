# PDF

Read, mark up, fill in and rearrange PDF files on this computer. Open any PDF from a folder, or
keep PDFs in your own list, with no account. Connect Soroi in Settings to use the PDFs in your list
in the web app at [pdf.soroi.dev](https://pdf.soroi.dev) and on your other computers.

![A lease with a highlight, an underline, a note, added text and a filled form](docs/pdf.png)

- **Read**: zoom, fit the width, page thumbnails, go to a page, search with every match marked,
  and select text to copy it.
- **Pages**: turn pages left or right, delete them, drag thumbnails to reorder them (Ctrl-click or
  Shift-click to take several), add the pages of another PDF at the end, and save the chosen pages
  as a new PDF.
- **Mark up**: highlight text (or drag a box where there is no text), draw, add text and add notes.
  Drag a mark to move it, double-click a text or note to change it, Delete removes it. Highlights,
  drawings and text are written into the page. Notes become real PDF notes, so other readers show
  them.
- **Forms**: fill in text fields, check boxes, radio buttons and lists. The values are saved in the
  form, so the form stays a form.
- **Save**: nothing changes until you save. Save writes over the PDF, Save as new keeps the old one,
  and the download button saves a copy anywhere, starting in Downloads. Undo and redo work on everything until then.
- **Copy and show**: the copy button puts the PDF on the clipboard as a file, with your changes, so
  you can paste it in a folder, mail or chat. The folder button shows the file in the file manager.
  A PDF from your list goes to Downloads first.
- **Print**: sends the PDF with your changes to the default printer (CUPS).
- **Sync**: off until you connect. PDF syncs your list every minute and a few seconds after a save.
  A PDF changed here and on the web keeps both: the copy from this computer gets
  "(this computer)" in its name. Open in browser shows a synced PDF in the web app.

PDF renders and writes PDFs with [PDFium](https://pdfium.googlesource.com/pdfium/), the engine of
Chrome. The packages bring their own copy in `lib/soroi-pdf`. Password-protected PDFs open for
reading; PDF does not change them.

![The list of PDFs](docs/list.png)

## Use

```
soroi-pdf                       # the list of PDFs
soroi-pdf offer.pdf             # open a file; Save writes over it
soroi-pdf offer.pdf --page 3    # open on page 3
soroi-pdf offer.pdf --search VAT
soroi-pdf offer.pdf --zoom 100  # open at 100% instead of the window's width
```

| Key                         | Does                                   |
| --------------------------- | -------------------------------------- |
| V, H, D, T, N               | Select, highlight, draw, text, note    |
| Ctrl+F                      | Search. Enter and Shift+Enter step     |
| Ctrl+C                      | Copy the selected text                 |
| Ctrl+Z, Ctrl+Y              | Undo, redo                             |
| Ctrl+S, Ctrl+Shift+S        | Save, save as new                      |
| Ctrl+P                      | Print                                  |
| Ctrl+O                      | Open a file                            |
| Ctrl+plus, Ctrl+minus, Ctrl+0 | Zoom in, zoom out, fit the width     |
| Page Up, Page Down          | Previous and next page                 |
| Delete                      | Remove the chosen mark                 |
| Esc                         | Close search, clear the selection      |

## Files

- `~/.local/share/soroi-pdf/pdfs/<id>.pdf` and `index.json`: the PDFs in your list.
- `~/.local/share/soroi-pdf/deleted.json` and `synced-with`: the sync state.
- `~/.local/share/soroi-pdf/recent.json`: files you opened from folders.
- `~/.cache/soroi-pdf/copied/`: the last PDF you copied as a file.
- `~/.config/soroi-pdf/settings`: `theme`, `crash_reports` and `server`.
- `~/.config/soroi-pdf/account`: the Soroi server and API token, readable only by you.

## Develop

```
apps/soroi-pdf/scripts/fetch-pdfium.sh x86_64-unknown-linux-gnu target/pdfium
cargo run -p soroi-pdf -- apps/soroi-pdf/tests/fixtures/lease.pdf
cargo test -p soroi-pdf
```

Without `target/pdfium`, set `SOROI_PDFIUM` to a `libpdfium.so` built for `chromium/8179`.
