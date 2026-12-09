# Soroi Desktop site design

Direction: plain, utilitarian product page that looks like the apps themselves. The screenshots carry
the page. It is the Lookout site's design, widened to six apps.

## Tokens

- Colors: Rosé Pine tokens in `src/styles.css` (`base`, `surface`, `overlay`, `muted`, `subtle`, `text`,
  `iris`, `foam`, `love`, `gold`, `rose`, `pine`, `hl-low`, `hl-med`, `hl-high`). Main on dark systems,
  dawn on light ones. Iris is the only accent in the page chrome. The app icons bring their own colors.
- Type: Geist (400 to 700) for text, Geist Mono for commands, labels and keys. Same fonts as the apps.
- Radius: `rounded-2xl` for screenshots, the install box and the app index, `rounded-lg` for rows and buttons.
- Shadow: `shadow-window`, tinted from the theme, only on screenshots and the install box.
- Motion: one staggered `rise` on the hero app index (transform and opacity only), off with
  `prefers-reduced-motion`. Hover moves the index arrow by `translate-x-1`.

## Layout

- Hero: 7/5 grid. Headline, text and install box on the left, the app picker on the right (a checkbox,
  the version and a link per app), grouped
  (Everyday, System tools, Desktop) with each group's platforms as plain mono text, never pills.
- "Linux and macOS" section right after the hero: which apps run where, and why.
- The apps follow in the same groups. Each group opens with a heading band (`bg-surface`, title, count,
  platforms, one sentence). One section per app, zig-zag on `lg` (text 5 columns, screenshot 7).
  Portrait screenshots (Dayglass) are capped at `max-w-xs`. An app without a screenshot gets one text
  column. Apps that run on macOS show a `brew install` line under the AUR line.
- "No account", "Themes" and "All your dev tools, in one place" (what Soroi is, with a link to soroi.dev)
  close the page. Facts are labelled `dl` lists with `divide-y`, never cards.

- App pages (`/dayglass`, route `$app`): the same catalog entry, then the extra screenshots from
  `more-shots.ts`, the install commands, the settings, the previous and next app, and the Soroi section. The
  home page links to them from the app headings and the arrows of the picker.
- Settings (`#settings` on each app page, data in `settings.ts`): the settings file with every key, its
  default and meaning, an example when the README has one, and every other file the app reads or writes.
  Copy comes from the app's README and `settings.rs`. `pnpm check:settings` fails when a page and
  `settings.rs` list different keys. Run it after any settings change and add new apps to `settings.ts`.

## Rules

- No eyebrow badges, no colored or gradient words in headings, no icon-in-a-square feature grids.
- Headings are plain nouns or app names. Copy says what each app does, in full sentences, and comes
  from the app's README so the page never claims more than the app does.
- Screenshots come from each app's `--demo` mode and live in `src/assets`, so their URLs change with
  their content. Never put them in `public/`: the server caches those for a long time.
- Install commands use the AUR names `soroi-<app>-bin`. A command can span lines with a trailing `\`.
  The yay/paru switch changes every Arch command and is remembered per viewer.
- "Any Linux" runs `public/install.sh`. The distributions in its note come from the glibc that the released
  binaries need (`objdump -T`). Check it again when the release runner changes.
- Pages are pre-rendered, and so is `sitemap.xml`. `sws.toml` sends `no-cache` for HTML and `immutable` for
  `/assets`. A new app goes in the page lists of `sws.toml` and in `install.sh`.
- Changes (`#changes` on each app page, data in `changelog.json`): every release with its `feat` and `fix`
  commits that touch `apps/<app>/`, newest four open, the rest behind a `details`. `release.sh` writes the
  file with `site/scripts/changelog.ts`, so write commit subjects users can read.
- Page URLs have no trailing slash. `/dayglass` and `/dayglass/` both answer with the page.

Last updated: 2026-12-02, settings on the app pages.
