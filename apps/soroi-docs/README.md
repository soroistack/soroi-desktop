# Docs

Documents on real pages on this computer: headings, lists, fonts, colours, tables and images, with
.docx and PDF in and out. Every document is saved on this computer first, with no account. Connect
Soroi in Settings to use the same documents in the web app at [docs.soroi.dev](https://docs.soroi.dev)
and on your other computers.

![A document](docs/document.png)

- **Pages**: A4 or Letter with 1 inch margins, like the web app. A block that does not fit moves to
  the next page, a heading stays with the text under it, and Ctrl+Enter starts a new page. A
  document breaks into pages at the same places here and on the web.
- **Text**: normal text, four heading levels, quotes and code. Bold, italic, underline,
  strikethrough, six fonts, 13 sizes, text colour and highlight. Left, center, right or justified.
- **Lists**: bullets and numbers, nested with Tab and Shift+Tab.
- **Tables and images** from the web app or a .docx file show on the page. Edit them on the web.
- **Word files**: open a .docx file (Ctrl+O, or drop it on the window) as a new document, with
  headings, lists, fonts, colours, tables, links and images. Download saves a .docx file that Word
  and LibreOffice open with the same styles.
- **Markdown files**: open a .md file the same way, with headings, lists, quotes, code, tables and
  links.
- **Text files**: open .txt, .json, .yaml, .toml, .xml, .log and code files the same way. A .txt file
  becomes normal text, the others keep their spaces in code blocks. The file itself never changes.
- **PDF**: Ctrl+P saves a PDF with the same pages and line breaks you see. The text stays text,
  so you can search and copy it.
- **Copy and show**: the download menu also copies the document as a Word or PDF file, to paste in a
  folder, mail or chat, or saves it in Downloads and shows it in the file manager.
- **Share**: when connected, Share copies a public read-only link to the document.
- **Sync**: off until you connect. Docs syncs whole documents every minute and a few seconds after
  you type. A document changed here and on the web keeps both: the copy from this computer gets
  "(this computer)" in its title.

Documents use the web app's format, so nothing changes on the way. A part this app cannot edit
yet, such as a table, stays as it is and still shows on the page.

![The list of documents](docs/list.png)

## Use

```
soroi-docs                      # the newest document, or a new one on the first start
soroi-docs --list               # the list of documents
soroi-docs offer.docx           # open a Word file as a new document
soroi-docs notes.md             # open a Markdown file as a new document
soroi-docs data.json            # open a text file as a new document
soroi-docs --doc "Offer"        # open a document by its title or id
```

| Key                               | Does                                   |
| --------------------------------- | -------------------------------------- |
| Ctrl+B, Ctrl+I, Ctrl+U            | Bold, italic, underline                |
| Ctrl+Shift+S                      | Strikethrough                          |
| Ctrl+Alt+1 to 4, Ctrl+Alt+0       | Heading 1 to 4, normal text            |
| Ctrl+Shift+8, Ctrl+Shift+7        | Bullets, numbers                       |
| Tab, Shift+Tab                    | Indent a list item, or outdent it      |
| Ctrl+Shift+L, E, R, J             | Align left, center, right, justify     |
| Shift+Enter, Ctrl+Enter           | Line break, page break                 |
| Ctrl+\\                           | Clear formatting                       |
| Ctrl+Z, Ctrl+Y                    | Undo, redo                             |
| Ctrl+N, Ctrl+O, Ctrl+P            | New document, open a file, save as PDF |
| Ctrl+click                        | Open a link                            |

## Fonts

The six fonts are the web app's: Arial, Calibri, Georgia, Times New Roman, Verdana and Courier
New. When a font is missing, Docs uses a look-alike, like a browser does: Liberation Sans, Carlito,
Gelasio, Liberation Serif, DejaVu Sans and Liberation Mono. Without any of them it uses Geist. PDF
files embed the fonts used, so they look the same on every computer.

## Files

- `~/.local/share/soroi-docs/documents/<id>.json`: one file per document.
- `~/.local/share/soroi-docs/deleted`: synced documents deleted here, for the next sync.
- `~/.cache/soroi-docs/files/`: images from the server, kept for offline use.
- `~/.cache/soroi-docs/copied/`: the last document you copied as a file.
- `~/.config/soroi-docs/settings`: `theme` and `server`.
- `~/.config/soroi-docs/account`: the Soroi server and API token, readable only by you.

## Develop

```
cargo run -p soroi-docs -- --demo                # made-up documents kept in memory, for screenshots
cargo test -p soroi-docs
SOROI_DOCS_TEST_URL=http://docs.soroi.localhost:3145 SOROI_DOCS_TEST_TOKEN=sd_… \
  cargo test -p soroi-docs -- --ignored live      # sync against a running Docs server
```
