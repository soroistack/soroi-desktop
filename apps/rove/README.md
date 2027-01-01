# Rove

A Chromium browser that keeps ads, trackers and cookie banners out. AI apps can use it too, over MCP.

- **Ads, trackers and cookie banners**: one switch, "Block ads and trackers". It uses EasyList, EasyPrivacy, and
  the cookie lists of Fanboy and uBlock, and a blocked file is never requested. On a cookie banner Rove presses "reject",
  or "essential only" when there is no reject button. It never presses "accept all", also when a list says so. A banner
  without a choice is hidden. An offer or a newsletter that opens over the page without a click is closed. It works in
  private windows too.
- **YouTube**: Rove skips sponsors and other parts of videos, and replaces clickbait titles and thumbnails. You choose what
  happens with each part in the settings. The data comes from viewers, through [SponsorBlock](https://sponsor.ajay.app/) and
  [DeArrow](https://dearrow.ajay.app/), under [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/). They
  get four characters of a hash, which fit many videos. For a frame that a viewer picked, DeArrow gets the ID of the video.
  Rove sends no votes, no views and no user ID. It works in private windows too.
- **Ads in YouTube videos**: videos start without ads, also on YouTube Music. "Block ads and trackers" turns this on and off.
  `src/extension/ads.js` does it. YouTube changes its player often, so look there first when an ad comes back.
- **Translate**: right-click a page and choose "Translate to English". The page changes in place, and the bar at the top has
  the other languages. The text of the page goes to Google Translate, only after this click.
- **New tab**: a dot chart of what was blocked on each of the last 30 days, and the sites you open most. Only the counts
  are saved, on this computer. After a restart, a button opens the tabs of the last time in the same window, with their
  groups and their history.
- **Your theme**: the window and the pages of Rove take the colors of your GTK theme when it is Rosé Pine, Catppuccin,
  Tokyo Night, Gruvbox, Nord or Dracula. With another theme they are light or dark like the desktop, and websites are
  too. A change shows at the next start.
- **Mail links** open your mail app. Without one, they open a new message in Gmail. A link for another app, like Telegram,
  asks first.
- **Extensions**: install them from the Chrome Web Store.
- **One browser for you and your AI apps**: they work in the same tabs, with the same logins. The site icon of a
  tab an AI app uses has a purple ring. In the tab on the screen, a cursor shows where the app reads, clicks and
  types.
- **A second Rove with its own logins**: `rove --space=work` opens another window that shares no cookies with the first
  one, for example one for each brand you post for. Its window has another color, and the new tab shows its name. The AI
  apps you connected work there with `--space=work` after `rove mcp`.
- **Its own pages**: `rove://settings`, `rove://extensions`, `rove://history` and `rove://downloads`. Tabs are on top or on
  the side, where Ctrl+Q makes them small or wide. The number on the Rove button is how many files were blocked on the
  page.
- **Developer tools** open at the right side of the page.

What Rove takes out of Chromium: bookmarks, profiles and sign-in, the password manager, saved addresses and cards,
casting, the reading list, Google Lens and Gemini, usage reports, and Safe Browsing. So Rove does
not warn about known fake sites. DuckDuckGo is the first search engine, and the settings have six others, including Google. For passwords,
add the password manager you use as an extension.

After a crash, the next start sends a report to the Soroi team: the error, the place in the code, the version and your
system. The settings turn it off, and they have a form for bugs and ideas.

What still comes from servers of Google: extensions and their updates, the spelling dictionary, and Chromium's own
security lists and video protection module.

## AI apps

Any app that supports MCP can use Rove. In `rove://settings`, "Connect an AI app" copies a command for Claude Code, or the
text for the MCP settings of another app. When the app starts, the settings show it as connected, and "Disconnect" cuts it
off at once. Each app has its own key. To start the server yourself, run `rove mcp --key KEY`.

Tools: `tabs`, `open_tab`, `close_tab`, `navigate`, `snapshot`, `click`, `type`, `scroll`, `hover`, `press`, `screenshot`,
`link`, `console`, `network`.
`open_tab` gives the page as short text, with an id for each link, button and field, and `click` and `type` give what
changed. Menus are one line, and long pages are cut: `snapshot` gives the rest. `scroll` is for lists that load more at the end,
and `screenshot` for charts, maps and photos. AI apps work in the background and
the tab you look at stays on the screen, but a link that a site opens in a new tab comes to the front.

`link` makes a link that you can open later, like `http://localhost:3000/orders#rove=9ceb44f0e959c4a2`. The app chooses what
the page gets: cookies, local storage, light or dark, and the size of a phone. So a preview on a dev server opens signed in.
The cookies are in a file that only your user can read, and not in the link. Rove deletes them after 30 days, at its next
start or with the next new link. In another browser the link opens the page without them.

**An AI app acts as you.** It can read and use every open tab with your logins. Text on a web page can try to give it
orders. Disconnect the apps you do not use.

What limits it:

- The tools talk to a socket file in `$XDG_RUNTIME_DIR` that only your user can open. There is no network port.
  Without a connected app, the file does not exist, and an app without its key is refused.
- It cannot open or read local files, the pages of Rove, or the pages of extensions.
- It cannot see private windows, and it cannot go past the warning about a wrong certificate.
- Values of password, card and one-time-code fields are left out, also when the page shows them somewhere else
  or turns the field into plain text. A password that a site prints on its *next* page is not recognized.
- A picture shows these fields as dots and leaves out frames from other sites. When the page shows such a value somewhere
  else, there is no picture.
- It cannot copy or paste, because your clipboard can hold a password.
- A link sets cookies and storage of its own site only.
- It cannot run its own scripts. While it works in a tab, downloads and file uploads are refused, and page dialogs get
  the answer "Cancel". Links for mail and other apps do nothing. It can open pages on this computer, such as your dev servers.

## Install

Arch Linux, from the AUR. It brings its own build of Chromium, so Rove looks and works the same everywhere:

```
yay -S soroi-rove-bin
```

From source: `scripts/install.sh rove`. It downloads the same Chromium library.

To develop without an installed Rove, run `apps/rove/scripts/fetch-cef.sh <folder>` and name the folder in `CEF_PATH`.

## Develop

```
cargo run -p rove               # your own data
cargo run -p rove -- --space=x  # its own logins, in ~/.local/share/rove/spaces/x
cargo run -p rove -- --demo     # test pages with ads and banners, no saved data
cargo run -p rove -- mcp --demo --key KEY # the MCP server for the demo
cargo test -p rove              # needs no CEF
cargo test -p rove -- --ignored # opens the browser and uses it like an AI app
```

The window, tabs and menus are Chromium's own. Blocking, cookie banners and the pages of Rove are an extension in
`src/extension`, which the app writes to its data folder at each start.

How Chromium becomes Rove:

- `trim.rs`: which menu entries stay, and the settings that turn features off.
- `names.rs`: copies of Chromium's language files with the name Rove, in `~/.cache/rove`.
- `pages.rs` and `plain.rs`: `chrome://settings` and the like open the page of Rove. The rare pages without one, such as
  `chrome://flags`, open in a window without an address.
- `cef/cef.patch`: what has no setting in CEF, such as the size of tabs and the side for developer tools.
  `.github/workflows/chromium.yml` builds the library with it on free GitHub runners, in several jobs of 6 hours at most.

For a new Chromium: set `branch` and `commit` of CEF in `cef/prepare.sh` and run the workflow by hand (about 10 hours).
Put its `rove-cef` file in a GitHub release named like `rove-cef-158.0.7-1`, and set the new name in
`scripts/fetch-cef.sh` (with the checksum) and in both `packaging/*/PKGBUILD`, and in `packaging/aur/PKGBUILD` of Twofold,
which uses this library too. The `cef` crate in `Cargo.toml` needs
the same main version.

## Why CEF

| Engine    | Chrome extensions | Window and tabs    | Size of the engine       |
| --------- | ----------------- | ------------------ | ------------------------ |
| CEF       | yes               | Chromium's own     | 380 MB                   |
| WebKitGTK | no                | to be built in GTK | part of many desktops    |
| wry       | no                | to be built in GTK | WebKitGTK on Linux       |
| Servo 0.9 | no                | to be built        | built into the app       |

Rove started on WebKitGTK and moved, because only Chromium runs Chrome extensions.
