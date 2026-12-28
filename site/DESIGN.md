# Soroi Desktop site design

Direction: the same look as soroi.dev and the web app landings (`apps/site` and `packages/ui/src/landing` in
the soroi repo). When their look changes, change this site too. The screenshots carry the app pages.

## Tokens

- Colors: the soroi.dev tokens in `src/styles.css` (`canvas`, `surface`, `raised`, `line`, `line-strong`, `fg`,
  `fg-muted`, `fg-subtle`, `ink`), dark and light by system. No accent color: buttons use ink, and the app
  icons and screenshots bring their own colors.
- Type: Unbounded for headings, Instrument Sans for text, JetBrains Mono for commands and versions.
- Radius: `rounded-panel` for cards and screenshots, `rounded-control` for buttons, rows and commands.
- Panels differ from the page by shade, with no border. Thin `line` dividers stay in lists and under the header.
- Links and buttons fade color in 150 ms (base layer).

## Layout

- Header: the soroi.dev header, with the Soroi mark (to soroi.dev), then Soroi Desktop. "Install" goes to
  `#install` of the page you are on.
- Hero: headline, text and two buttons on the left. On the right `AppFinder`, a search list like the soroi.dev
  switcher (Ctrl+K, arrows, Enter). A click on a row opens the app's page, never a checkbox.
- "The apps": one card per app in the groups Everyday, System tools and Desktop. The whole card opens the app's
  page. It shows the first sentence of the app's summary and the top of its screenshot.
- "Install" is the only place with checkboxes: tick apps, copy one command for all of them.
- Every other block is a `Section`: heading and text in one column, content in the other two. Labelled facts are a
  `FactList`, never cards.
- App pages (`/dayglass`, route `$app`): name, summary, Install and the screenshot, "What you get", the extra
  screenshots from `more-shots.ts`, the install commands, the settings, the changes, and links to the other apps.
  A portrait screenshot (Dayglass) sits beside the text. Rove also has `RoveTest`, the measured times and tokens of AI
  apps. Change its numbers only after a new test, and its text with them.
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

Last updated: 2026-12-21, the soroi.dev look.
