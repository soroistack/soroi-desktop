# Lookout site design

Direction: plain, utilitarian product page that looks like the app itself. The screenshots carry the page.

## Tokens

- Colors: Rosé Pine tokens in `src/styles.css` (`base`, `surface`, `overlay`, `muted`, `subtle`, `text`,
  `iris`, `foam`, `love`, `gold`, `rose`, `pine`, `hl-low`, `hl-med`, `hl-high`). Main on dark systems,
  dawn on light ones. Iris is the only accent.
- Type: Montserrat (400 to 700) for text, JetBrains Mono for commands, labels and keys. Same fonts as the app.
- Radius: `rounded-2xl` for screenshots and the install box, `rounded-lg` for rows and buttons.
- Shadow: `shadow-window`, tinted from the theme, only on screenshots and the install box.

## Rules

- No eyebrow badges, no colored or gradient words in headings, no icon-in-a-square feature grids.
- Headings are plain nouns ("Themes", "Keys"). Copy says what the app does, in full sentences.
- Facts are a labelled list (`dl`), not cards.
- Screenshots come from `lookout --demo` (`scripts/shot.sh`) and are imported from `src/assets`, so their
  URLs change with their content. Never put them in `public/`: the server caches those for a long time.
- Pages are pre-rendered. `sws.toml` sends `no-cache` for HTML and `immutable` for `/assets`.

Last updated: 2026-11-27, no-slop pass.
