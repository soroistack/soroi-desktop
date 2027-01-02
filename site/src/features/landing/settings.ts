// Text in backticks shows as code. scripts/check-settings.ts compares the keys with each app's settings.rs.

export type SettingKey = {
  key: string;
  default: string;
  /** Absent for `theme`: the page lists the theme keys. */
  meaning?: string;
};

export type AppFile = { paths: string[]; holds: string };

export type AppSettings = {
  /** The app's own settings file. Absent when the app has none. */
  file?: string;
  /** True when the app writes the file on each change in its window. False when only you write it. */
  writes?: boolean;
  keys?: SettingKey[];
  example?: string;
  note?: string;
  files?: AppFile[];
};

const CRASH_REPORTS: SettingKey = {
  key: "crash_reports",
  default: "true",
  meaning:
    "`true` sends a crash report to the Soroi team on the next start after a crash. `false` sends nothing by itself. Bug reports go only when you press Send.",
};

export const APP_SETTINGS: Record<string, AppSettings> = {
  dayglass: {
    file: "~/.config/dayglass/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      { key: "week_numbers", default: "true", meaning: "`true` shows week numbers." },
      {
        key: "calendar",
        default: "local: Personal",
        meaning:
          "One line per calendar: `<color> <on|off> <url> <name>`. Colors: `iris`, `foam`, `love`, `gold`, `rose` and `pine`. Soroi calendars are `soroi:<id>` and come and go with your Soroi list.",
      },
    ],
    example:
      "theme=system\nweek_numbers=true\ncalendar=iris on local: Personal\ncalendar=foam on notes: Notes\ncalendar=love on https://example.com/work.ics Work",
    note: "Only you can read the file, because calendar links are secret.",
    files: [
      { paths: ["~/.local/share/dayglass/local.ics"], holds: "The events you add in Dayglass." },
      { paths: ["~/.local/state/dayglass/reminders"], holds: "Which reminders were sent or snoozed." },
      { paths: ["~/.cache/dayglass/"], holds: "A copy of each feed and of your Soroi calendars, so the calendar opens offline." },
      {
        paths: ["~/.config/dayglass/account"],
        holds: "The Soroi server and API token, after you connect. Only you can read it.",
      },
      { paths: ["~/.local/share/soroi-notes/pages/"], holds: "Read only: the Notes pages that have a date." },
    ],
  },
  lookout: {
    file: "~/.config/lookout/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      {
        key: "sort",
        default: "cpu",
        meaning: "The column to sort by: `pid`, `user`, `cpu`, `mem`, `threads`, `state`, `time` or `command`.",
      },
      { key: "desc", default: "true", meaning: "`true` sorts from high to low." },
    ],
    note: "The tree view is not saved, so each start opens the list.",
  },
  uplink: {
    file: "~/.config/uplink/settings",
    writes: true,
    keys: [{ key: "theme", default: "system" }, CRASH_REPORTS],
    note: "Networks and their passwords stay in NetworkManager, so nmcli and other tools see the same ones.",
  },
  earshot: {
    file: "~/.config/earshot/settings",
    writes: true,
    keys: [{ key: "theme", default: "system" }, CRASH_REPORTS],
    note: "Volumes, default devices and profiles stay in the sound server, PipeWire or PulseAudio.",
  },
  lineup: {
    file: "~/.config/lineup/settings",
    writes: true,
    keys: [{ key: "theme", default: "system" }, CRASH_REPORTS],
    files: [
      {
        paths: ["~/.config/hypr/displays-lineup.lua"],
        holds:
          "On Hyprland: the screen layout, written by Keep and required from `hyprland.lua`. Screens that are not plugged in keep their rules, so each desk gets its own layout back.",
      },
      {
        paths: ["~/.config/monitors.xml"],
        holds: "On GNOME: Keep asks GNOME to save the layout here. GNOME writes the file, not Lineup.",
      },
    ],
  },
  tailor: {
    file: "~/.config/tailor/settings",
    writes: true,
    keys: [{ key: "theme", default: "system" }, CRASH_REPORTS],
    note: "Tailor edits the files below in place. Keys it does not own and comments stay as they are. Before its first change to `hyprland.lua` it saves `hyprland.lua.before-tailor`. `tailor --print` shows the `tailor.lua` it would write.",
    files: [
      {
        paths: ["~/.config/gtk-3.0/settings.ini", "~/.config/gtk-4.0/settings.ini"],
        holds: "GTK theme, icons, fonts and cursor. Tailor also sets them with `gsettings`.",
      },
      { paths: ["~/.icons/default/index.theme"], holds: "The default cursor for X11 apps." },
      { paths: ["~/.config/qt6ct/qt6ct.conf", "~/.config/qt5ct/qt5ct.conf"], holds: "Qt style, icons and fonts." },
      { paths: ["~/.config/Kvantum/kvantum.kvconfig"], holds: "The Kvantum theme." },
      {
        paths: ["~/.config/hypr/tailor.lua"],
        holds: "Keyboard, touchpad, cursor and shortcuts, applied live with `hyprctl`. Also the night light autostart.",
      },
      { paths: ["~/.config/hypr/hyprsunset.conf"], holds: "The night light." },
      {
        paths: ["~/.config/mimeapps.list", "~/.config/xdg-terminals.list"],
        holds: "Default apps, and the default terminal.",
      },
      {
        paths: ["/etc/NetworkManager/system-connections/"],
        holds: "Your own DNS servers for a connection, set with `nmcli`. NetworkManager writes the file, not Tailor.",
      },
    ],
  },
  standby: {
    file: "~/.config/standby/settings",
    writes: true,
    keys: [{ key: "theme", default: "system" }, CRASH_REPORTS],
    note: "`standby --print-idle` and `standby --print-system` show what Standby would write, without writing it. Values in `/etc/tlp.conf` win over the drop-in, and Standby warns when that file sets them.",
    files: [
      {
        paths: ["~/.config/hypr/hypridle.conf"],
        holds:
          "Idle timers: dim, lock, screen off and suspend. The first write keeps your file as `hypridle.conf.before-standby`.",
      },
      { paths: ["/etc/tlp.d/90-standby.conf"], holds: "Power profiles and the charge limit. Needs root." },
      { paths: ["/etc/udev/rules.d/90-standby.rules"], holds: "The CPU power limit. Needs root." },
      { paths: ["/etc/sysctl.d/90-standby.conf"], holds: "Swap settings for compressed memory. Needs root." },
      { paths: ["/etc/systemd/logind.conf.d/90-standby.conf"], holds: "Lid actions. Needs root." },
    ],
  },
  manifest: {
    file: "~/.config/manifest/settings",
    writes: true,
    keys: [{ key: "theme", default: "system" }, CRASH_REPORTS],
  },
  bough: {
    file: "~/.config/bough/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      { key: "recent", default: "", meaning: "One line per repository you opened, newest first. Bough keeps the last 12." },
    ],
  },
  roundtrip: {
    file: "~/.config/roundtrip/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      { key: "project", default: "", meaning: "The project that was open last." },
    ],
    files: [
      {
        paths: ["~/.local/share/roundtrip/"],
        holds: "A folder per project: its description, your values and own cases, and the last calls.",
      },
    ],
  },
  twofold: {
    file: "~/.config/twofold/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      { key: "boxes", default: "true", meaning: "`false` hides the boxes around what changed." },
      { key: "scroll_together", default: "true", meaning: "`false` lets each page scroll alone." },
      { key: "width", default: "1280", meaning: "How wide a page is laid out, in pixels. `pane` is the width of the pane." },
    ],
    files: [
      { paths: ["~/.local/share/twofold/recent.json"], holds: "The reviews you opened, for the start page." },
      { paths: ["~/.local/share/twofold/web/"], holds: "The cookies and logins of the pages, for each side." },
    ],
  },
  nib: {
    file: "~/.config/nib/settings",
    keys: [
      { key: "theme", default: "system" },
      { key: "font_size", default: "14", meaning: "The size of the text." },
      { key: "relative_numbers", default: "on", meaning: "`off` counts the lines from the top of the file." },
      { key: "scroll_off", default: "15", meaning: "Lines that stay visible above and below the cursor." },
      { key: "wrap", default: "on", meaning: "`off` cuts long lines at the edge of the window." },
      { key: "autosave", default: "on", meaning: "`on` saves when you leave insert mode, the file or the window." },
      { key: "format_on_save", default: "on", meaning: "Formats with the project's own formatter, else with the language server." },
      { key: "blame", default: "on", meaning: "`on` shows who changed the line, after its end." },
      { key: "inlay_hints", default: "off", meaning: "`on` shows types and parameter names between the code." },
      { key: "sessions", default: "on", meaning: "`on` opens the files of last time in the same folder." },
      { key: "tree_width", default: "34", meaning: "Columns of the file tree." },
      { key: "map <keys>", default: "", meaning: "Your own key: `map` in normal mode, `vmap` with a selection, `imap` while you type." },
      { key: "server.<name>", default: "", meaning: "Another command for a language server. `off` turns it off." },
      { key: "formatter.<language>", default: "", meaning: "Another formatter, like `ruff format -`. `off` turns it off." },
    ],
    example: "theme = nord\nscroll_off = 5\nmap <leader>w = :w<CR>\nserver.eslint = off",
    writes: true,
    note: "In Nib, type `:` and pick Settings to open the file. A save there works at once.",
    files: [{ paths: ["~/.local/state/nib/"], holds: "Sessions, undo history, review marks and comments, and unsaved text after a crash." }],
  },
  moorings: {
    file: "~/.config/moorings/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      { key: "all", default: "false", meaning: "`true` also lists databases, system services and desktop apps." },
    ],
  },
  gangway: {
    file: "~/.config/gangway/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      {
        key: "client",
        default: "auto",
        meaning: "`auto` connects with OpenSSH when it is installed, else with the built-in client. `openssh` or `built-in` picks one.",
      },
      { key: "check", default: "true", meaning: "`false` stops the SSH port checks on start and on refresh." },
      { key: "tailscale", default: "true", meaning: "`false` hides the Tailscale peers." },
      { key: "lan", default: "true", meaning: "`false` hides the SSH servers that Avahi finds on the local network." },
      {
        key: "terminal",
        default: "",
        meaning: "The terminal that Connect opens, like `foot`. Empty: `$TERMINAL`, then the first one found.",
      },
      { key: "pins", default: "", meaning: "The pinned hosts, separated by commas. Gangway writes it when you pin." },
    ],
    files: [
      {
        paths: ["~/.ssh/config"],
        holds: "The hosts. Gangway reads it with its Include files, and Add host writes a new Host block at its end.",
      },
      { paths: ["~/.ssh/known_hosts"], holds: "Host keys. The built-in client checks them and adds new ones." },
      { paths: ["~/.local/state/gangway/history"], holds: "When you last connected to each host, one line per host." },
    ],
  },
  mailroom: {
    file: "~/.config/mailroom/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      { key: "smtp", default: "127.0.0.1:1025", meaning: "Where apps send mail. Mailpit's port, so an app set up for Mailpit needs no change." },
      { key: "http", default: "127.0.0.1:8025", meaning: "The Mailpit-style API for tests. Empty turns it off." },
      { key: "keep", default: "500", meaning: "The newest mails to keep. Older ones are deleted. `0` keeps all." },
    ],
    files: [
      {
        paths: ["~/.local/share/mailroom/mail/"],
        holds: "The caught mail: one .eml file per mail as it came in, and a .json file with the envelope and the read flag.",
      },
      {
        paths: ["~/.config/systemd/user/mailroom.service", "~/Library/LaunchAgents/dev.soroi.mailroom.plist"],
        holds: "Written by the Keep catching when closed switch. It runs mailroom --serve at login.",
      },
      { paths: ["~/.cache/mailroom/"], holds: "HTML pages and attachments that Mailroom opens in other apps." },
    ],
  },
  dispatch: {
    file: "~/.config/soroi-dispatch/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      { key: "folder", default: "", meaning: "The start folder of new tasks. Empty: your home folder." },
      { key: "account", default: "", meaning: "The Claude login new tasks use, by name, like `claudep`. Empty: the first one found." },
      {
        key: "accounts",
        default: "",
        meaning:
          "Your Claude logins as `name:dir` pairs, like `work:, me:~/.claude-me`. Empty: Dispatch finds plain `claude`, aliases that set `CLAUDE_CONFIG_DIR` and `~/.claude-*` folders.",
      },
      {
        key: "names",
        default: "",
        meaning: "Your own names for the logins as `name:label` pairs, like `claude:Work,claudep:Personal`. Settings sets it.",
      },
      {
        key: "permission_mode",
        default: "auto",
        meaning: "Claude Code's permission mode: `auto`, `acceptEdits`, `manual`, `plan`, `dontAsk` or `bypassPermissions`.",
      },
      { key: "model", default: "", meaning: "The model for new turns, like `opus` or `sonnet`. Empty: Claude Code's own default." },
      { key: "effort", default: "", meaning: "`low`, `medium`, `high`, `xhigh` or `max`. Empty: the login's own effort setting." },
      { key: "claude", default: "", meaning: "The Claude Code program. Empty: `claude` on your PATH." },
      {
        key: "cleanup_days",
        default: "7",
        meaning: "Days a card stays in Done before Dispatch cleans up after the task and deletes the card: `0`, `1`, `3`, `7` or `14`. `0`: never.",
      },
      { key: "done_graph", default: "false", meaning: "Shows the live graph instead of the cards in the Done column. `v` on the board sets it." },
      {
        key: "config_dir",
        default: "",
        meaning: "Read from older settings files only: picks `account` by its folder. Saving Settings drops it.",
      },
    ],
    files: [
      {
        paths: ["~/.local/share/soroi-dispatch/tasks.json"],
        holds: "The board: each task with its title, folder, column, Claude Code session and transcript.",
      },
      {
        paths: ["~/.local/share/soroi-dispatch/runs/"],
        holds: "One folder per running turn: its Claude Code output and the pipe for your messages. A turn keeps running here after you close the window.",
      },
      {
        paths: ["~/.local/share/soroi-dispatch/history.jsonl"],
        holds: "A line per task when you mark it done and when cleanup deletes its card, for Stats.",
      },
      {
        paths: ["~/.cache/soroi-dispatch/tokens.json"],
        holds: "Token counts per day read from Claude Code's session logs, for Stats. Delete it to read the logs again.",
      },
      {
        paths: ["~/.local/share/soroi-dispatch/inbox/"],
        holds: "Task files that another program drops here. Dispatch adds each one to the board and deletes the file.",
      },
      {
        paths: ["~/.cache/soroi-dispatch/pasted/", "~/.cache/soroi-dispatch/previews/"],
        holds: "Images you pasted into a message, and the screenshots Claude saves as previews.",
      },
      {
        paths: ["~/.claude/"],
        holds: "Read by Claude Code, not by Dispatch: your login, settings and sessions. Dispatch runs `claude` and never reads them.",
      },
    ],
  },
  tidings: {
    file: "~/.config/tidings/settings",
    writes: true,
    keys: [{ key: "theme", default: "system" }, CRASH_REPORTS],
    files: [
      {
        paths: ["~/.config/tidings/rules"],
        holds:
          "One `App = silent` or `App = block` line per app. Silent shows no popup, block also keeps it out of the history. Tidings reads the file for each notification, so a change works at once.",
      },
      { paths: ["~/.local/share/tidings/history.jsonl"], holds: "The notification history, one JSON line per notification." },
    ],
  },
  headroom: {
    file: "~/.config/headroom/settings",
    writes: true,
    keys: [{ key: "theme", default: "system" }, CRASH_REPORTS],
    files: [{ paths: ["~/.cache/headroom/"], holds: "The last scan of each folder." }],
  },
  upkeep: {
    file: "~/.config/upkeep/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      { key: "sort", default: "risk", meaning: "The column to sort by: `risk`, `name`, `repo`, `change` or `size`." },
      { key: "desc", default: "true", meaning: "`true` sorts from high to low." },
    ],
    files: [
      {
        paths: ["~/.cache/upkeep/apt/"],
        holds: "On Debian and Ubuntu: a private copy of the package lists, so the check needs no root.",
      },
    ],
  },
  beacon: {
    file: "~/.config/beacon/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      {
        key: "emoji_tone",
        default: "default",
        meaning: "The skin tone: `light`, `medium-light`, `medium`, `medium-dark` or `dark`.",
      },
      { key: "claude_binary", default: "claude", meaning: "The Claude Code CLI." },
      { key: "claude_model", default: "haiku", meaning: "The `--model` for answers." },
      { key: "claude_effort", default: "low", meaning: "The `--effort` for answers." },
      {
        key: "claude_config_dir",
        default: "",
        meaning: "`CLAUDE_CONFIG_DIR` for Claude. Empty uses the environment.",
      },
    ],
    files: [
      { paths: ["~/.local/state/beacon/usage"], holds: "Launch counts, so the apps you use most come first." },
      {
        paths: ["~/.local/state/beacon/clipboard"],
        holds: "The clipboard history: the last 300 texts, up to 256 KB each. Only you can read it.",
      },
      { paths: ["~/.local/state/beacon/emoji"], holds: "The emojis you used last, so they come first." },
    ],
  },
  skyline: {
    file: "~/.config/skyline/settings",
    writes: false,
    keys: [
      { key: "theme", default: "rose-pine" },
      CRASH_REPORTS,
      { key: "output", default: "", meaning: "The screens for the bar, like `DP-1, eDP-1`. Empty: every screen." },
      { key: "position", default: "top", meaning: "`top` or `bottom`." },
      {
        key: "left",
        default: "clock | calendar | workspaces",
        meaning: "The modules on the left. `|` starts a new pill. Modules without `|` between them share one pill.",
      },
      { key: "center", default: "window", meaning: "The modules in the middle." },
      {
        key: "right",
        default: "tray | network battery | backlight | notifications volume updates",
        meaning: "The modules on the right.",
      },
      { key: "clock_format", default: "%A   %d. %B %Y   %H:%M:%S", meaning: "A chrono format string." },
      {
        key: "font",
        default: "",
        meaning: "Any installed font family, like `Fira Sans`. Empty: the bundled Geist.",
      },
      {
        key: "font_size",
        default: "16",
        meaning: "Text size in pixels, from 8 to 32. The bar, pills and icons grow with it.",
      },
      {
        key: "<module>.<button>",
        default: "",
        meaning:
          "A shell command for a click on that module. The buttons are `click`, `middle_click` and `right_click`. Empty turns the default off. By default a right click opens the module's Soroi app.",
      },
    ],
    example:
      "theme = rose-pine\noutput = DP-1, eDP-1\nposition = top\nleft = clock | calendar | workspaces\ncenter = window\nright = tray | network battery | backlight | notifications volume updates\nfont = Fira Sans\nfont_size = 16\nvolume.right_click = pavucontrol\nnetwork.right_click = kitty nmtui",
    note: "Skyline reloads the file within a second after you save it. Layout, position and output changes restart the bar. The modules are `clock`, `calendar`, `workspaces`, `window`, `tray`, `network`, `battery`, `backlight`, `notifications`, `volume` and `updates`.",
  },
  notes: {
    file: "~/.config/soroi-notes/settings",
    writes: true,
    keys: [{ key: "theme", default: "system" }, CRASH_REPORTS],
    note: "The default Soroi server is `https://notes.soroi.dev`. Change it in Settings, with `--server` or with `SOROI_NOTES_URL`.",
    files: [
      {
        paths: ["~/.local/share/soroi-notes/pages/"],
        holds: "One JSON file per page, with the title, the text, the date and the task state.",
      },
      { paths: ["~/.local/share/soroi-notes/files/"], holds: "Images you added." },
      { paths: ["~/.local/share/soroi-notes/cache/"], holds: "Images that came from Soroi." },
      { paths: ["~/.local/share/soroi-notes/sync.json"], holds: "The sync state. It is empty until you connect Soroi." },
      {
        paths: ["~/.config/soroi-notes/account"],
        holds: "The Soroi server and API token, after you connect. Only you can read it.",
      },
    ],
  },
  sheets: {
    file: "~/.config/soroi-sheets/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      {
        key: "server",
        default: "https://sheets.soroi.dev",
        meaning: "The Soroi server that Connect uses. Set it in Settings before you connect.",
      },
    ],
    files: [
      {
        paths: ["~/.local/share/soroi-sheets/books/"],
        holds: "One JSON file per sheet, with its tabs, cells and column widths.",
      },
      {
        paths: ["~/.local/share/soroi-sheets/deleted", "~/.local/share/soroi-sheets/synced-with"],
        holds: "The sync state: synced sheets you deleted here, and the server they synced with. Empty until you connect Soroi.",
      },
      {
        paths: ["~/.config/soroi-sheets/account"],
        holds: "The Soroi server and API token, after you connect. Only you can read it.",
      },
    ],
  },
  pdf: {
    file: "~/.config/soroi-pdf/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      {
        key: "server",
        default: "https://pdf.soroi.dev",
        meaning: "The Soroi server that Connect uses. Set it in Settings before you connect.",
      },
    ],
    files: [
      {
        paths: ["~/.local/share/soroi-pdf/pdfs/", "~/.local/share/soroi-pdf/index.json"],
        holds: "The PDFs in your list, and their names and page counts. Files you open from a folder stay in that folder.",
      },
      {
        paths: ["~/.local/share/soroi-pdf/recent.json"],
        holds: "The files you opened from folders lately.",
      },
      {
        paths: ["~/.local/share/soroi-pdf/deleted.json", "~/.local/share/soroi-pdf/synced-with"],
        holds: "The sync state: synced PDFs you deleted here, and the server they synced with. Empty until you connect Soroi.",
      },
      {
        paths: ["~/.cache/soroi-pdf/copied/"],
        holds: "The last PDF you copied as a file, until you copy another one.",
      },
      {
        paths: ["~/.config/soroi-pdf/account"],
        holds: "The Soroi server and API token, after you connect. Only you can read it.",
      },
    ],
  },
  docs: {
    file: "~/.config/soroi-docs/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      {
        key: "server",
        default: "https://docs.soroi.dev",
        meaning: "The Soroi server that Connect uses. Set it in Settings before you connect.",
      },
    ],
    files: [
      {
        paths: ["~/.local/share/soroi-docs/documents/"],
        holds: "One JSON file per document, in the web app's format.",
      },
      {
        paths: ["~/.local/share/soroi-docs/deleted"],
        holds: "Synced documents you deleted here, so the next sync deletes them on the server. Empty until you connect Soroi.",
      },
      {
        paths: ["~/.cache/soroi-docs/files/"],
        holds: "Images from the server, kept so documents show them offline.",
      },
      {
        paths: ["~/.cache/soroi-docs/copied/"],
        holds: "The last document you copied as a file, until you copy another one.",
      },
      {
        paths: ["~/.config/soroi-docs/account"],
        holds: "The Soroi server and API token, after you connect. Only you can read it.",
      },
    ],
  },
  secrets: {
    file: "~/.config/soroi-secrets/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      { key: "lock_minutes", default: "10", meaning: "Locks the vault after this many minutes without use. `0` never locks on its own." },
      { key: "clear_clipboard_secs", default: "30", meaning: "Clears a copied value from the clipboard after this many seconds. `0` leaves it there." },
      { key: "backups", default: "on", meaning: "`on` writes one encrypted backup file a day and keeps the newest 30. `off` writes none." },
      {
        key: "backup_dir",
        default: "~/.local/share/soroi-secrets/backups",
        meaning: "The folder for the daily backup files. A synced folder keeps a copy off this computer.",
      },
    ],
    files: [
      {
        paths: ["~/.local/share/soroi-secrets/account.json", "~/.local/share/soroi-secrets/vault.json"],
        holds: "The account keys and the items, versions and trash. Everything in them is encrypted with your master password and secret key.",
      },
      {
        paths: ["~/.config/soroi-secrets/run-allowed"],
        holds: "Commands that may use secrets without asking: one line per folder, command and list of `secret://` references.",
      },
      {
        paths: ["~/.config/hypr/hyprland.lua"],
        holds: "Settings > Fill shortcut adds the Ctrl+Shift+L line that runs `soroi-secrets fill`.",
      },
    ],
  },
  chat: {
    file: "~/.config/soroi-chat/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      { key: "notifications", default: "true", meaning: "`true` shows a desktop notification for mentions, direct messages and personal chats." },
      { key: "background", default: "true", meaning: "`true` keeps Chat in the tray when its window is closed and starts it there when you log in. Linux only." },
      {
        key: "server",
        default: "https://chat.soroi.dev",
        meaning: "The Soroi Chat server that Connect uses. Set it in the window before you connect.",
      },
    ],
    files: [
      {
        paths: ["~/.config/soroi-chat/account"],
        holds: "The Soroi server and API token, after you connect. Only you can read it.",
      },
      {
        paths: ["~/.config/soroi-chat/drafts-*"],
        holds: "Your drafts and unsent messages, one file for Personal and each workspace. Only you can read them. Signing out removes them.",
      },
      {
        paths: ["~/.config/autostart/soroi-chat-tray.desktop"],
        holds: "Starts the tray icon when you log in. Turning off Run with the window closed removes it.",
      },
      {
        paths: ["~/.cache/soroi-chat/"],
        holds: "Pictures, emojis and opened files from the server. Signing out removes them.",
      },
    ],
  },
  posts: {
    file: "~/.config/soroi-posts/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      { key: "work", default: "true", meaning: "`false` stops Claude on this computer." },
      { key: "login", default: "", meaning: "The Claude Code login to use, by the name in Settings. Empty: the first one that is connected to Rove." },
      { key: "server", default: "https://posts.soroi.dev", meaning: "The Soroi Posts server that Connect uses. Set it before you connect." },
    ],
    files: [
      { paths: ["~/.config/soroi-posts/account"], holds: "The Soroi server and API token, after you connect. Only you can read it." },
      { paths: ["~/.cache/soroi-posts/texts.json"], holds: "Answers you changed and did not post yet." },
      { paths: ["~/.local/share/rove/spaces/"], holds: "The Rove window of each brand, with its logins." },
    ],
  },
  photos: {
    file: "~/.config/soroi-photos/settings",
    writes: true,
    keys: [
      {
        key: "folder",
        default: "none",
        meaning: "A folder to back up, with its subfolders. One line per folder. Add and remove them in the window.",
      },
      { key: "paused", default: "false", meaning: "true stops the backup until you resume it in the window or the tray." },
      { key: "scan_minutes", default: "5", meaning: "How often the folders are looked through for new and changed files. 1 to 1440." },
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      {
        key: "server",
        default: "https://photos.soroi.dev",
        meaning: "The Soroi Photos server that Connect uses. Set it in Settings before you connect.",
      },
    ],
    files: [
      {
        paths: ["~/.config/soroi-photos/account"],
        holds: "The Soroi server and API token, after you connect. Only you can read it.",
      },
      {
        paths: ["~/.local/share/soroi-photos/index.json"],
        holds: "Each backed-up file's size, modified time and SHA-256, so unchanged files are not read again.",
      },
      {
        paths: ["~/.local/state/soroi-photos/status.json"],
        holds: "What the backup in the tray does now, for the window and --status.",
      },
      {
        paths: ["~/.config/autostart/soroi-photos-tray.desktop"],
        holds: "Starts the backup in the tray at login. Connect turns it on; turn it off in Settings. Linux only.",
      },
    ],
  },
  time: {
    file: "~/.config/soroi-time/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      {
        key: "server",
        default: "https://time.soroi.dev",
        meaning: "The Soroi Time server that Connect uses. Set it in Settings before you connect.",
      },
    ],
    files: [
      {
        paths: ["~/.local/share/soroi-time/time.json"],
        holds: "Your projects and entries, while Time is not connected to Soroi.",
      },
      {
        paths: ["~/.config/soroi-time/account"],
        holds: "The Soroi server and API token, after you connect. Only you can read it.",
      },
      {
        paths: ["~/.config/autostart/soroi-time-tray.desktop"],
        holds: "Starts the tray at login, when you turn it on in Settings. Linux only.",
      },
    ],
  },
  tether: {
    file: "~/.config/tether/tether.conf",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      { key: "font_family", default: "Geist Mono", meaning: "Any installed monospace font, by family or by full name like `GeistMono NF Medium`." },
      { key: "font_size", default: "11", meaning: "In points. Ctrl+Shift+= and Ctrl+Shift+- change it for the session." },
      { key: "ligatures", default: "yes", meaning: "`no` turns programming ligatures off." },
      { key: "disable_ligatures", default: "never", meaning: "Kitty's name for the same thing: `always` turns them off." },
      { key: "background_opacity", default: "1.0", meaning: "0 to 1. Below 1 the desktop shows through." },
      { key: "scrollback_lines", default: "10000" },
      { key: "cursor_shape", default: "block", meaning: "`block`, `beam` or `underline`." },
      { key: "cursor_blink_interval", default: "0.5", meaning: "Seconds. `0` stops blinking." },
      { key: "cursor_stop_blinking_after", default: "15", meaning: "Seconds after the last key press." },
      { key: "copy_on_select", default: "yes", meaning: "`no` copies only with Ctrl+Shift+C." },
      { key: "window_padding_width", default: "0", meaning: "Space around the text, in pixels." },
      { key: "shell", default: ".", meaning: "The program for new panes. `.` is your login shell." },
      { key: "shell_integration", default: "enabled", meaning: "`disabled` stops the prompt marks that jump between prompts and open the last output." },
      { key: "tab_bar_min_tabs", default: "2" },
      { key: "enable_audio_bell", default: "no" },
      { key: "kitty_mod", default: "ctrl+shift", meaning: "The modifiers that `kitty_mod` in a shortcut stands for." },
      { key: "clear_all_shortcuts", default: "no", meaning: "`yes` drops the default shortcuts, so only your `map` lines work." },
      { key: "map", default: "", meaning: "A shortcut in Kitty's syntax, like `map kitty_mod+t new_tab`. One line per shortcut." },
    ],
    note: "The file uses Kitty's syntax and option names, and `color0` to `color15`, `foreground` and `background` override the theme. Tether reloads it when it changes.",
  },
  burrow: {
    file: "~/.config/burrow/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      { key: "sort", default: "name", meaning: "The column to sort by: `name`, `size`, `kind` or `modified`." },
      { key: "desc", default: "false", meaning: "`true` reverses the order." },
      { key: "hidden", default: "false", meaning: "`true` shows hidden files." },
      {
        key: "clean_downloads",
        default: "false",
        meaning: "`true` moves items in Downloads that did not change for 30 days to the trash, each time Burrow opens.",
      },
      { key: "view", default: "list", meaning: "`grid` shows folders as a grid of thumbnails." },
      {
        key: "server",
        default: "",
        meaning: "One line per network share you connected to, newest first. The sidebar offers them again.",
      },
    ],
    files: [
      {
        paths: ["~/.config/gtk-3.0/bookmarks"],
        holds: "Read only: the bookmarks in the sidebar, the same list as in Nautilus and the GTK file chooser.",
      },
      { paths: ["~/.cache/burrow/index"], holds: "The search index." },
      { paths: ["~/.local/state/burrow/picked"], holds: "The last folders the file chooser opened and saved in." },
      {
        paths: [
          "~/.local/share/xdg-desktop-portal/portals/burrow.portal",
          "~/.local/share/dbus-1/services/org.freedesktop.impl.portal.desktop.burrow.service",
          "~/.config/xdg-desktop-portal/<desktop>-portals.conf",
        ],
        holds: "Written by `burrow --install-portal` and removed by `burrow --remove-portal`.",
      },
    ],
  },
  matinee: {
    file: "~/.config/matinee/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      { key: "volume", default: "100", meaning: "The volume in percent, 0 to 150." },
      { key: "muted", default: "false", meaning: "`true` starts muted." },
      { key: "sub_scale", default: "1.00", meaning: "Subtitle size, 0.3 to 3. Shift+F and Shift+G change it." },
      { key: "autoplay", default: "true", meaning: "`false` stops at the end of a file instead of playing the next one in the folder." },
    ],
    files: [
      {
        paths: ["~/.local/state/matinee/history"],
        holds: "Where each file stopped, its length and when it played, for resume and the recent list. One line per file.",
      },
      { paths: ["~/Pictures/"], holds: "Frames saved with S, named by the time, the file and the position." },
    ],
  },
  jukebox: {
    file: "~/.config/jukebox/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      { key: "client_id", default: "", meaning: "Your client ID from the Spotify dashboard. The first start shows how to make it." },
      { key: "sound", default: "false", meaning: "`true` plays on this computer: it runs Spotify's Soloist player while Jukebox is open." },
      { key: "loudness", default: "auto", meaning: "How Soloist evens out loud and quiet songs: `auto`, `quiet`, `normal`, `loud` or `off`." },
      { key: "exclusive", default: "false", meaning: "`true` gives Soloist the sound card for itself. Other apps stay silent." },
      { key: "volume", default: "40", meaning: "Soloist's volume at the next start, 0 to 100. Jukebox saves the last one." },
      { key: "skip_guide", default: "false", meaning: "`true` after Not now in the first-start guide. Settings opens the guide again." },
    ],
    files: [
      { paths: ["~/.local/share/jukebox/token"], holds: "The Spotify sign-in, readable only by you. Disconnect deletes it." },
      {
        paths: ["~/.local/share/jukebox/mixes.json", "~/.local/share/jukebox/together.json", "~/.local/share/jukebox/new.json"],
        holds: "Your mixes with their scores, which artists fit together, and the songs of New for you. Disconnect deletes all three.",
      },
      { paths: ["~/.local/share/jukebox/removed.json"], holds: "The playlists that drop the songs you skip, and the songs that left, so you can put them back." },
      { paths: ["~/.local/share/jukebox/kept.json"], holds: "The playlists, albums and podcasts you put in the sidebar." },
      { paths: ["~/.local/share/jukebox/soloist/", "~/.cache/jukebox/"], holds: "Spotify's Soloist player with its key and sign-in, and its cache of up to 1 GB." },
    ],
  },
  swarm: {
    file: "~/.config/swarm/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      { key: "folder", default: "~/Downloads", meaning: "The folder for new torrents. A change restarts the torrents." },
      { key: "down_limit", default: "0", meaning: "Download limit in KB/s. `0` is no limit." },
      { key: "up_limit", default: "0", meaning: "Upload limit in KB/s. `0` is no limit." },
      { key: "port", default: "6881", meaning: "The port other peers connect to. A taken port falls back to a free one." },
      { key: "seed_ratio", default: "0", meaning: "Pauses a torrent when uploaded / size reaches this. `0` seeds until you pause." },
      { key: "player", default: "system", meaning: "Where Play opens: `system` (the default video player), a desktop file like `mpv.desktop`, or a command. Swarm adds the link to the command." },
      { key: "archive", default: "true", meaning: "`false` stops searching the Internet Archive." },
      { key: "piratebay", default: "true", meaning: "`false` stops searching The Pirate Bay." },
      { key: "torrents_csv", default: "true", meaning: "`false` stops searching Torrents-CSV." },
      { key: "solidtorrents", default: "true", meaning: "`false` stops searching SolidTorrents." },
      { key: "source", default: "", meaning: "A Torznab source as `name|url|api key`, one line per source. Jackett and Prowlarr show the URL." },
    ],
    files: [
      { paths: ["~/.local/share/swarm/session/"], holds: "The torrents and their progress, so they resume after a restart." },
      { paths: ["~/.local/share/swarm/dht.json"], holds: "Known DHT nodes, for a fast start." },
      { paths: ["~/.local/share/swarm/stream-token"], holds: "The secret part of the local stream links." },
    ],
  },  pinhole: {
    file: "~/.config/pinhole/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      { key: "strip", default: "true", meaning: "`false` hides the filmstrip." },
      { key: "details", default: "false", meaning: "`true` opens the details panel." },
      { key: "slide", default: "4", meaning: "Seconds per image in the slideshow. The menu offers 2, 4, 8, 15 and 30." },
      { key: "export_format", default: "keep", meaning: "The type in the optimize dialog: `keep`, `jpeg`, `webp` or `png`." },
      { key: "export_quality", default: "80", meaning: "JPEG and WebP quality, 1 to 100. WebP at 100 is lossless." },
      { key: "export_size", default: "0", meaning: "The longest side in pixels. `0` keeps the size." },
    ],
    files: [{ paths: ["~/.cache/pinhole/thumbs/"], holds: "Thumbnails for the filmstrip." }],
  },
  viewfinder: {
    file: "~/.config/viewfinder/settings",
    writes: false,
    keys: [CRASH_REPORTS],
    note: "Screenshots go to your Pictures folder with names like `2026-12-02T14:05:09-screenshot.png`, and recordings to your Videos folder as `…-recording.mp4`. `xdg-user-dir` names both folders. `--theme <key>` picks a theme for one start.",
  },
  rove: {
    note: "The settings are the page `rove://settings` in the browser.",
    files: [
      { paths: ["~/.local/share/rove/chromium/"], holds: "History, cookies, extensions and the numbers on the new tab." },
      { paths: ["~/.local/share/rove/spaces/"], holds: "The same for each `rove --space=NAME`." },
      { paths: ["~/.config/rove/ai-apps.json"], holds: "The AI apps you connected and their keys. Only you can read it." },
      { paths: ["~/.cache/rove/"], holds: "The block lists." },
    ],
  },
  latch: {
    file: "~/.config/latch/settings",
    writes: false,
    keys: [
      { key: "theme", default: "rose-pine" },
      CRASH_REPORTS,
      { key: "wallpaper", default: "", meaning: "A JPEG, PNG or WebP. Empty: the theme's base color." },
      { key: "quotes", default: "", meaning: "A text file with one quote per line." },
      { key: "clock_font", default: "", meaning: "A fontconfig pattern, as `fc-match` takes it. Empty: the bundled Geist." },
      { key: "quote_font", default: "", meaning: "A fontconfig pattern for the quote. Empty: the bundled Geist." },
      {
        key: "pam_service",
        default: "latch",
        meaning: "The PAM file in `/etc/pam.d` that checks your password. Without `latch`: `hyprlock`, `swaylock` or `login`.",
      },
    ],
    example:
      "wallpaper = ~/Pictures/wall.jpg\nquotes = ~/quotes.md\ntheme = rose-pine\nclock_font = sans-serif:semibold\nquote_font = sans-serif\npam_service = latch",
    files: [{ paths: ["/etc/pam.d/latch"], holds: "Installed by the packages." }],
  },
  backdrop: {
    file: "~/.config/backdrop/settings",
    writes: true,
    keys: [
      { key: "theme", default: "system" },
      CRASH_REPORTS,
      { key: "mode", default: "picture", meaning: "`picture` keeps one wallpaper on. `timed` changes it with the time." },
      { key: "picture", default: "builtin:mist", meaning: "The wallpaper for `picture`: a path, or `builtin:` and a built-in name." },
      { key: "effect", default: "grow", meaning: "How a change looks: `grow`, `wave`, `wipe`, `fade` or `none`." },
      { key: "library", default: "~/Pictures/Wallpapers", meaning: "Your pictures, and one subfolder per set." },
      { key: "set", default: "", meaning: "The set for `timed`, by folder name, or `Ridges` or `Fjord`." },
      { key: "every", default: "60", meaning: "Minutes between images, for sets that are not named by hour." },
      { key: "pin", default: "", meaning: "Written for older versions. Backdrop reads it only from files without `mode`." },
      { key: "link", default: "", meaning: "A symlink that always points at the shown image, for lock screens." },
    ],
    example:
      "mode=picture\npicture=builtin:mist\neffect=grow\nlibrary=~/Pictures/Wallpapers\nset=lakeside\nevery=60\nlink=~/Pictures/Wallpapers/current.jpg\ntheme=system",
    note: "`backdrop --daemon` draws the wallpaper. The window and `backdrop --apply` reach it over `$XDG_RUNTIME_DIR/backdrop.sock`.",
    files: [
      { paths: ["~/.cache/backdrop/thumbs/"], holds: "Thumbnails." },
      { paths: ["~/.local/share/backdrop/"], holds: "The built-in wallpapers, painted on first use." },
    ],
  },
};
