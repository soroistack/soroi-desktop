# Sheets

Spreadsheets on this computer: sheets with tabs, cells with a value or a formula, formats, column
widths, Excel, OpenDocument and CSV files in and out. Every sheet is saved on this computer first,
with no account. Connect Soroi in Settings to use the same sheets in the web app at [sheets.soroi.dev](https://sheets.soroi.dev)
and on your other computers.

![A sheet](docs/sheet.png)

- **Formulas**: `SUM`, `AVERAGE`, `MIN`, `MAX`, `COUNT`, `COUNTA`, `IF`, `IFERROR`, `AND`, `OR`,
  `NOT`, `ROUND`, `INT`, `ABS`, `SQRT`, `MOD`, `POWER`, `CONCAT`, `CONCATENATE`, `LEN`, `UPPER`,
  `LOWER`, `TRIM`, `LEFT`, `RIGHT`, `SUMIF` and `COUNTIF`, with `+ - * / ^ & %` and comparisons.
  References work across tabs: `=Prices!B2`, `='Trip costs'!A1:A9`.
- **Point at cells while you type a formula**: after `=`, an operator, `(` or `,`, click a cell to
  add its address, or drag across cells to add a range like `B2:D8`. Shift-click grows the last
  reference into a range. The arrow keys point at cells too, and Shift with an arrow grows the range.
  Every reference in the formula gets a colored box in the grid.
- **References keep pointing at the same cells** when you insert or delete rows and columns or
  rename a tab.
- **Formats**: bold, italic, left, center or right, number, percent or euro (`1 234.50 €`), six
  fill colours, and clear formatting. They look the same in the web app.
- **Share**: when connected, Share copies a public read-only link to the sheet. Anyone with it
  sees every tab in the browser. Turn the link off from the same menu; the old link stops working.
- **Files**: open .xlsx, .ods, .csv and .tsv files (drop them on the window, or Ctrl+O) as a new
  sheet. Export the sheet as .xlsx or .ods with every tab, formulas, bold and italic, or the open tab
  as .csv or .tsv. Copy the open tab as CSV, copy the path of the sheet's file, or show the file in
  the file manager (also from the folder button in the list).
- **Sync**: off until you connect. Sheets syncs whole sheets every minute and a few seconds after
  you type. A sheet changed here and on the web keeps both: the copy from this computer gets
  "(this computer)" in its title.

The same formula engine runs in the web app. Both pass the cases in
`src/formula/cases.json`, a copy of the web app's file.

![The list of sheets](docs/list.png)

## Use

```
soroi-sheets                    # the newest sheet, or a new one on the first start
soroi-sheets --list             # the list of sheets
soroi-sheets bank.csv           # open a CSV, .xlsx or .ods file as a new sheet
soroi-sheets --book "Budget"    # open a sheet by its title or id
```

| Key                       | Does                                      |
| ------------------------- | ----------------------------------------- |
| Arrows, Tab, Enter        | Move. Shift selects, Ctrl jumps to the end of a block |
| Typing                    | Replaces the cell. Enter or F2 edits it   |
| Esc                       | Cancels the edit                          |
| Delete                    | Clears the selection                      |
| Ctrl+C, Ctrl+X, Ctrl+V    | Copy, cut and paste. Formulas move along  |
| Ctrl+D, Ctrl+R            | Fill down, fill right                     |
| Ctrl+B, Ctrl+I            | Bold, italic                              |
| Ctrl+Z, Ctrl+Y            | Undo, redo                                |
| Ctrl+N, Ctrl+O            | New sheet, open a file                    |
| Ctrl+T                    | New tab                                   |

Double-click a tab to rename it. Right-click it to move or delete it.

## Files

- `~/.local/share/soroi-sheets/books/<id>.json`: one file per sheet.
- `~/.local/share/soroi-sheets/deleted` and `synced-with`: the sync state.
- `~/.config/soroi-sheets/settings`: `theme` and `server`.
- `~/.config/soroi-sheets/account`: the Soroi server and API token, readable only by you.

## Develop

```
cargo run -p soroi-sheets -- --demo              # made-up sheets kept in memory, for screenshots
scripts/shot.sh docs/sheet.png --demo            # screenshot on a hidden Hyprland output
cargo test -p soroi-sheets
```
