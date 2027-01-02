import backdropIcon from "~/assets/icons/backdrop.svg";
import beaconIcon from "~/assets/icons/beacon.svg";
import boughIcon from "~/assets/icons/bough.svg";
import burrowIcon from "~/assets/icons/burrow.svg";
import chatIcon from "~/assets/icons/chat.svg";
import tetherIcon from "~/assets/icons/tether.svg";
import dayglassIcon from "~/assets/icons/dayglass.svg";
import dispatchIcon from "~/assets/icons/dispatch.svg";
import docsIcon from "~/assets/icons/docs.svg";
import earshotIcon from "~/assets/icons/earshot.svg";
import gangwayIcon from "~/assets/icons/gangway.svg";
import headroomIcon from "~/assets/icons/headroom.svg";
import jukeboxIcon from "~/assets/icons/jukebox.svg";
import latchIcon from "~/assets/icons/latch.svg";
import lineupIcon from "~/assets/icons/lineup.svg";
import lookoutIcon from "~/assets/icons/lookout.svg";
import mailroomIcon from "~/assets/icons/mailroom.svg";
import mcpIcon from "~/assets/icons/mcp.svg";
import manifestIcon from "~/assets/icons/manifest.svg";
import mooringsIcon from "~/assets/icons/moorings.svg";
import nibIcon from "~/assets/icons/nib.svg";
import twofoldIcon from "~/assets/icons/twofold.svg";
import notesIcon from "~/assets/icons/notes.svg";
import pdfIcon from "~/assets/icons/pdf.svg";
import photosIcon from "~/assets/icons/photos.svg";
import secretsIcon from "~/assets/icons/secrets.svg";
import sheetsIcon from "~/assets/icons/sheets.svg";
import matineeIcon from "~/assets/icons/matinee.svg";
import pinholeIcon from "~/assets/icons/pinhole.svg";
import postsIcon from "~/assets/icons/posts.svg";
import roundtripIcon from "~/assets/icons/roundtrip.svg";
import roveIcon from "~/assets/icons/rove.svg";
import skylineIcon from "~/assets/icons/skyline.svg";
import standbyIcon from "~/assets/icons/standby.svg";
import swarmIcon from "~/assets/icons/swarm.svg";
import tailorIcon from "~/assets/icons/tailor.svg";
import tidingsIcon from "~/assets/icons/tidings.svg";
import timeIcon from "~/assets/icons/time.svg";
import upkeepIcon from "~/assets/icons/upkeep.svg";
import uplinkIcon from "~/assets/icons/uplink.svg";
import viewfinderIcon from "~/assets/icons/viewfinder.svg";
import beaconShot from "~/assets/screenshots/beacon.png";
import boughShot from "~/assets/screenshots/bough.png";
import burrowShot from "~/assets/screenshots/burrow.png";
import chatShot from "~/assets/screenshots/chat.png";
import tetherShot from "~/assets/screenshots/tether.png";
import dayglassShot from "~/assets/screenshots/dayglass.png";
import dispatchShot from "~/assets/screenshots/dispatch.png";
import docsShot from "~/assets/screenshots/docs.png";
import earshotShot from "~/assets/screenshots/earshot.png";
import gangwayShot from "~/assets/screenshots/gangway.png";
import headroomShot from "~/assets/screenshots/headroom.png";
import jukeboxShot from "~/assets/screenshots/jukebox.png";
import latchShot from "~/assets/screenshots/latch.png";
import lineupShot from "~/assets/screenshots/lineup.png";
import lookoutShot from "~/assets/screenshots/lookout.png";
import mailroomShot from "~/assets/screenshots/mailroom.png";
import manifestShot from "~/assets/screenshots/manifest.png";
import mooringsShot from "~/assets/screenshots/moorings.png";
import nibShot from "~/assets/screenshots/nib.png";
import twofoldShot from "~/assets/screenshots/twofold.png";
import notesShot from "~/assets/screenshots/notes.png";
import pdfShot from "~/assets/screenshots/pdf.png";
import photosShot from "~/assets/screenshots/photos.png";
import secretsShot from "~/assets/screenshots/secrets.png";
import sheetsShot from "~/assets/screenshots/sheets.png";
import matineeShot from "~/assets/screenshots/matinee.png";
import pinholeShot from "~/assets/screenshots/pinhole.png";
import postsShot from "~/assets/screenshots/posts.png";
import roundtripShot from "~/assets/screenshots/roundtrip.png";
import roveShot from "~/assets/screenshots/rove.png";
import skylineShot from "~/assets/screenshots/skyline.png";
import standbyShot from "~/assets/screenshots/standby.png";
import swarmShot from "~/assets/screenshots/swarm.png";
import tailorShot from "~/assets/screenshots/tailor.png";
import tidingsShot from "~/assets/screenshots/tidings.png";
import timeShot from "~/assets/screenshots/time.png";
import upkeepShot from "~/assets/screenshots/upkeep.png";
import uplinkShot from "~/assets/screenshots/uplink.png";
import viewfinderShot from "~/assets/screenshots/viewfinder.png";

import { REPO } from "./links";
import brews from "./brews.json";
import debs from "./debs.json";
import versions from "./versions.json";

export type GroupId = "both" | "system" | "desktop";

export const GROUPS: { id: GroupId; title: string; platforms: string; note: string }[] = [
  {
    id: "both",
    title: "Everyday",
    platforms: "Linux and macOS",
    note: "The calendar, your notes and your photo backup hold your data, and a system monitor is useful on any computer.",
  },
  {
    id: "system",
    title: "System tools",
    platforms: "Linux and macOS",
    note: "Tools for the parts of Linux that usually need a terminal: networks, sound, screens, devices, dev servers, SSH hosts, test mail, Claude Code tasks, notifications, disks and updates.",
  },
  {
    id: "desktop",
    title: "Desktop",
    platforms: "Linux and macOS",
    note: "The pieces around your windows: a status bar, a launcher, a browser, a terminal, notes, files, images, videos, music, torrents, screenshots, the lock screen and the wallpaper.",
  },
];

export type Screenshot = { src: string; alt: string; width: number; height: number };

export type DesktopApp = {
  id: string;
  name: string;
  job: string;
  group: GroupId;
  summary: string;
  facts: [string, string][];
  icon: string;
  shot?: Screenshot;
  systems: string;
  /** The folder in apps/, when it is not the id. */
  dir?: string;
  /** Replaces the AUR command while the app has no release. */
  install?: string;
  /** The Soroi web app that holds the same data after Connect, at <web>.soroi.dev. */
  web?: string;
};

export const APPS: DesktopApp[] = [
  {
    id: "dayglass",
    name: "Dayglass",
    job: "Calendar",
    group: "both",
    summary:
      "Click the clock in your bar, or Dayglass in the macOS menu bar, and a month grid with the day's agenda drops down. Add your own events at once, with no account. Google Calendar works with one pasted link.",
    facts: [
      ["Feeds", "Google, Outlook, iCloud, Fastmail, Proton and any other iCal feed."],
      ["Bar", "The menu bar on macOS and waybar on Linux show the event that runs now or comes next."],
      ["Offline", "Every feed is cached, so it opens at once and syncs in the background every 10 minutes."],
      ["Reminders", "Remind me on an event sends a desktop notification. Pages with a date in Notes show in the calendar too."],
      ["Soroi", "Connect Soroi Calendar in Calendars to see your calendars and add events to them from the bar."],
    ],
    icon: dayglassIcon,
    shot: {
      src: dayglassShot,
      alt: "Dayglass: a month grid with a dot per calendar on each day, and the selected day's events below it",
      width: 800,
      height: 1400,
    },
    systems: "macOS in the menu bar, and Linux with waybar",
  },
  {
    id: "lookout",
    name: "Lookout",
    job: "System monitor",
    group: "both",
    summary:
      "htop, in a window. It shows each CPU core, memory, swap and load, and lists every process, so you can find the one that misbehaves and stop it.",
    facts: [
      ["Filter", "Press / and type part of a name, a command line, a folder, a user or a PID."],
      ["Tree", "Press Tab to group processes by app and service, with the total CPU and memory of each group."],
      ["Cost", "Around 3% of one core. It samples every 1.5 seconds and redraws only on change."],
    ],
    icon: lookoutIcon,
    shot: {
      src: lookoutShot,
      alt: "Lookout: a bar per CPU core, memory, swap, load average and the process list with the folder of each process",
      width: 1360,
      height: 860,
    },
    systems: "macOS and Linux",
  },
  {
    id: "uplink",
    name: "Uplink",
    job: "Network manager",
    group: "system",
    summary:
      "Wi-Fi, wired and VPN connections, live traffic and your addresses on one screen. It drives NetworkManager, so it works next to nm-applet, nmtui and the GNOME or KDE settings.",
    facts: [
      ["Connect", "Enter or a double click. A wrong password asks again and leaves no broken profile behind."],
      ["Settings", "Connect automatically, metered, custom DNS, and the saved password, per network."],
      ["Private", "Passwords go to nmcli on stdin, never on the command line, so other users cannot see them."],
    ],
    icon: uplinkIcon,
    shot: {
      src: uplinkShot,
      alt: "Uplink: internet status, download and upload graphs, the Wi-Fi networks in range and the details of the connected network",
      width: 1600,
      height: 1025,
    },
    systems: "Linux with NetworkManager, and macOS",
  },
  {
    id: "earshot",
    name: "Earshot",
    job: "Volume control",
    group: "system",
    summary:
      "Outputs and the apps that play on the left, inputs and the apps that record on the right. It does what pavucontrol does, on one screen, for PipeWire and PulseAudio.",
    facts: [
      ["Levels", "A live meter under every slider. It turns gold near clipping and red at clipping."],
      ["Apps", "Volume, mute and the output or input for each app that plays or records."],
      ["Profiles", "Sound card profiles, for example a Bluetooth codec or HDMI."],
    ],
    icon: earshotIcon,
    shot: {
      src: earshotShot,
      alt: "Earshot: output devices and playing apps on the left, input devices and recording apps on the right, each with a volume slider and a level meter",
      width: 1600,
      height: 1031,
    },
    systems: "Linux with PipeWire or PulseAudio, and macOS",
  },
  {
    id: "lineup",
    name: "Lineup",
    job: "Display manager",
    group: "system",
    summary:
      "See which screens are plugged in and which ports are empty, drag screens into place, and set resolution, refresh rate, scale, rotation, mirroring and brightness. Changes take effect at once.",
    facts: [
      ["Arrange", "Drag a screen and it snaps flush to its neighbours, with edges and centers in line."],
      ["Safe", "After Apply, the old layout comes back in 15 seconds unless you press Keep."],
      ["Brightness", "External screens over DDC/CI, so you never reach for the buttons on the screen."],
    ],
    icon: lineupIcon,
    shot: {
      src: lineupShot,
      alt: "Lineup: three screens side by side in the arrangement, the list of screens and ports, and the resolution, refresh rate and scale of the selected screen",
      width: 1600,
      height: 1025,
    },
    systems: "Linux on Hyprland, GNOME, KDE Plasma, Sway, niri, wlroots and X11, and macOS",
  },
  {
    id: "tailor",
    name: "Tailor",
    job: "Settings and appearance",
    group: "system",
    summary:
      "One place for what you otherwise set up by hand on a fresh install: GTK and Qt themes, icons, fonts, cursor, keyboard layouts, app shortcuts, touchpad, brightness, night light, default apps and DNS. Every change applies at once.",
    facts: [
      ["Real previews", "Each theme shows as a small window in its own colors, with its real icons and cursors."],
      ["GTK and Qt", "Writes gsettings, settings.ini, qt6ct, qt5ct and Kvantum, so both kinds of apps match."],
      ["Hyprland", "Keyboard, touchpad and cursor apply live and are saved to one tailor.lua."],
      ["Shortcuts", "Pick an app and press a key. A taken key is never replaced without asking."],
    ],
    icon: tailorIcon,
    shot: {
      src: tailorShot,
      alt: "Tailor: the list of settings pages, and the Appearance page with the color scheme and a grid of GTK themes, each drawn as a small window in its own colors",
      width: 1600,
      height: 1058,
    },
    systems: "Linux on Hyprland, and macOS",
  },
  {
    id: "standby",
    name: "Standby",
    job: "Power and idle",
    group: "system",
    summary:
      "Power profiles, the battery charge limit, idle timers and what the lid does, on one screen. It writes the configs of TLP, hypridle and logind for you, and keeps your own lines.",
    facts: [
      ["Battery", "Stop charging at 80 percent to keep the battery healthy, and see its health and cycles."],
      ["Idle", "Dim, lock, screen off and suspend timers, each for plugged in and on battery."],
      ["One password", "Nothing changes until you apply. Apply asks for your password once."],
    ],
    icon: standbyIcon,
    shot: {
      src: standbyShot,
      alt: "Standby: the battery with its charge limit and power profiles on the left, idle timers for plugged in and on battery and the lid actions on the right",
      width: 1600,
      height: 1025,
    },
    systems: "Linux on Hyprland with TLP, and macOS with pmset",
  },
  {
    id: "manifest",
    name: "Manifest",
    job: "Device manager",
    group: "system",
    summary:
      "Every piece of hardware in your computer and everything plugged into it, its driver and its live state, on one screen. It reads sysfs, so it needs no root and no daemon.",
    facts: [
      ["Live", "Plug something in and it shows at once. Clock, load, temperature and battery update every two seconds."],
      ["Drivers", "The driver and kernel module of each device, and the modules that would fit a device that has none."],
      ["Actions", "Eject a USB drive, mount its partitions, switch Wi-Fi or Bluetooth, connect a paired device."],
    ],
    icon: manifestIcon,
    shot: {
      src: manifestShot,
      alt: "Manifest: devices grouped as processor, graphics, monitors, storage, network and Bluetooth, and the details and outputs of the selected graphics card",
      width: 1600,
      height: 1025,
    },
    systems: "Linux and macOS",
  },
  {
    id: "moorings",
    name: "Moorings",
    job: "Dev servers",
    group: "system",
    summary:
      "Which dev servers run on this computer, and what each port shows. For the moments when five projects are up and you no longer know which one is on 3001.",
    facts: [
      ["What it is", "The repository, Git worktree, branch and tool behind each port, from Vite and Next.js to Laravel and Docker."],
      ["What it shows", "The page title, favicon and HTTP status, so a server that is up but broken stands out."],
      ["Act", "Open the page, copy its URL, open its folder, or stop its whole process tree."],
    ],
    icon: mooringsIcon,
    shot: {
      src: mooringsShot,
      alt: "Moorings: dev servers grouped by repository with their ports and page titles, and the selected server with its URL, status, branch, folder and processes",
      width: 1600,
      height: 1058,
    },
    systems: "Linux and macOS",
  },
  {
    id: "bough",
    name: "Bough",
    job: "Git graph",
    group: "system",
    summary:
      "Your branches as coloured lanes, each commit with its diff, and the everyday git actions one key away. A small, fast alternative to GitKraken with no account.",
    facts: [
      ["Commit", "Uncommitted changes sit on top of the graph. Stage whole files or single hunks, write the message, commit."],
      ["Asks first", "Merge, rebase and everything that can lose work say what will happen before they run."],
      ["Your git", "It runs the git on your computer, so your config, hooks, SSH keys and logins work as in a terminal."],
    ],
    icon: boughIcon,
    shot: {
      src: boughShot,
      alt: "Bough: branches, tags and stashes on the left, the commit graph with coloured lanes in the middle, and the selected commit with its author, hash and changed files on the right",
      width: 1600,
      height: 1000,
    },
    systems: "Linux and macOS. It needs git.",
  },
  {
    id: "nib",
    name: "Nib",
    job: "Code editor",
    group: "system",
    summary:
      "Review the code your AI agent writes. See every change side by side, comment on the lines and paste the comments back to the agent. A small, fast editor with the Vim keys you know and nothing to set up.",
    facts: [
      ["Review", "Space g v shows all changes. Mark a file as reviewed and go to the next one. The diff follows along while the agent works."],
      ["Comments", "Write them on a line or a selection. One key copies them all as a message for the agent, with the file, the line and the code."],
      ["Nothing to memorize", "Press Space and Nib shows what comes next. The : box finds every command by its name. To quit, close the window."],
      ["Vim keys", "Motions, operators, macros, registers, text objects and :s work as in Neovim."],
      ["Worktrees", "Go to another project or worktree in the same window. The one that changed last comes first."],
      ["Built in", "Language servers, search, a file tree, blame, staging, merge conflicts, a terminal and a Markdown preview. No plugins."],
    ],
    icon: nibIcon,
    shot: {
      src: nibShot,
      alt: "Nib: the changed files of a café app on the left, the old and the new text of one file side by side, and a comment for the agent under a new line",
      width: 1600,
      height: 1000,
    },
    systems: "Linux and macOS. Text search needs ripgrep.",
  },
  {
    id: "twofold",
    name: "Twofold",
    job: "Visual review",
    group: "system",
    summary:
      "See what your AI agent changed. The old and the new version run next to each other, with the changed part marked: web pages, pictures, even two builds of a game. Go through the changes with the arrow keys.",
    facts: [
      ["Live", "Both sides run for real. Click, type and scroll, and open menus in each of them."],
      ["Games", "Any Wayland program runs in the panes. Act on both sends your keys and mouse to both sides, so two builds play the same moves."],
      ["Marked", "The agent names what changed and Twofold draws a box around it. In two pictures it finds the differences itself."],
      ["Flip", "Space puts both versions in one place, one after the other. A shift of a few pixels jumps out."],
      ["For the agent", "twofold --guide teaches it to write a review. --check opens every change without a window and says what is wrong before you see it."],
    ],
    icon: twofoldIcon,
    shot: {
      src: twofoldShot,
      alt: "Twofold: the page of a café before and after a change, with a box around the order link on the left and around the new order button on the right",
      width: 1600,
      height: 1000,
    },
    systems: "Arch Linux. It uses the Chromium of Rove, which installs with it.",
  },
  {
    id: "roundtrip",
    name: "Roundtrip",
    job: "API client",
    group: "system",
    summary:
      "Try every endpoint of your project in one window, like in Postman, but you never fill in a collection. Your AI agent reads the code, writes the inputs and the flows, and updates them when the code changes.",
    facts: [
      ["Try it", "Each endpoint comes with cases: the input that works and the ones the code refuses. One key sends them all."],
      ["Flows", "Watch a purchase go through the API call by call, with what happens in the database and the queue on the way."],
      ["Up to date", "When a route file changes, Roundtrip says so until your agent looked at it. A hook makes that automatic."],
      ["Start", "Copy the prompt from the first screen into Claude Code, or another agent, in your project folder. An OpenAPI file works too."],
    ],
    icon: roundtripIcon,
    shot: {
      src: roundtripShot,
      alt: "Roundtrip: flows and endpoints of a café API on the left, the flow of buying a coffee as arrows between you, the API, the database and Stripe in the middle, and the answer of the last step on the right",
      width: 1600,
      height: 1000,
    },
    systems: "Linux and macOS",
  },
  {
    id: "gangway",
    name: "Gangway",
    job: "SSH hosts",
    group: "system",
    summary:
      "Every host in your SSH config in one list, plus your Tailscale peers and the SSH servers on your network. Filter, see which ones answer, and connect with Enter. Like Wishlist, as a window.",
    facts: [
      ["What it reads", "~/.ssh/config as ssh reads it, with Include and Host * blocks. A comment above a Host line becomes its note."],
      ["What it shows", "Whether the SSH port answers, how fast, and the server software. It never logs in to check."],
      ["Connect", "Opens a terminal with ssh. Without OpenSSH, its own client connects, with your keys and known_hosts."],
    ],
    icon: gangwayIcon,
    shot: {
      src: gangwayShot,
      alt: "Gangway: SSH hosts grouped into pinned, SSH config and Tailscale with their state, and the selected host with its ssh command, server software, address, user, key and options",
      width: 1600,
      height: 1057,
    },
    systems: "Linux and macOS",
  },
  {
    id: "mailroom",
    name: "Mailroom",
    job: "Mail catcher",
    group: "system",
    summary:
      "Catches the mail your local apps send, so you can read the sign-up mail, the reset link or the invoice without sending anything. Listens on Mailpit's port 1025, so an app set up for Mailpit needs no change.",
    facts: [
      ["What it catches", "Every mail sent to 127.0.0.1:1025 over SMTP, with any login. Nothing is ever sent on."],
      ["What it shows", "The mail as the reader sees it, drawn by its own HTML engine. Also the text, HTML source, headers, source and attachments."],
      ["For tests", "Mailpit's API on port 8025: list, search, the latest mail and delete, with the same JSON."],
    ],
    icon: mailroomIcon,
    shot: {
      src: mailroomShot,
      alt: "Mailroom: caught mails with sender, subject and time, and the selected order mail with its sender, recipient and text",
      width: 1600,
      height: 1026,
    },
    systems: "Linux and macOS",
  },
  {
    id: "dispatch",
    name: "Dispatch",
    job: "Claude Code board",
    group: "system",
    summary:
      "Claude Code tasks on a small kanban board instead of a pile of chats. Each card stays in Working while Claude works and moves to Needs you with one line on what it needs from you. You move it to Done when all of it is ready. Runs on your own Claude Code login, so your subscription pays.",
    facts: [
      ["Needs you", "A permission, a question, a failure or a result to check, each in one line. Answer a permission with y, a or d right on the board."],
      ["Keyboard", "c creates a task, Tab jumps to the next card that needs you, Enter opens it, Ctrl+Enter marks it done. No mouse needed."],
      ["Local", "Tasks stay on this computer, with no account. A task goes on in its own Claude Code session, even after you close the window."],
    ],
    icon: dispatchIcon,
    shot: {
      src: dispatchShot,
      alt: "Dispatch: three columns Working, Needs you and Done, with the use of two Claude logins on top and three cards waiting for the user: a failed build, a question about an icon color and a Bash permission",
      width: 1600,
      height: 1000,
    },
    systems: "Linux and macOS",
    dir: "soroi-dispatch",
    install: `git clone ${REPO}\ncd soroi-desktop\nscripts/install.sh soroi-dispatch`,
  },
  {
    id: "mcp",
    name: "MCP",
    job: "Apps for your AI",
    group: "system",
    summary:
      "One MCP server that lets your AI app use the Soroi apps you have installed. Ask Claude, Codex, Cursor or any other app that speaks MCP to find a file, clear disk space, update your apps or find a scene in a video.",
    facts: [
      ["All apps", "Burrow, Headroom, Upkeep, Matinee, Dispatch, Notes, Lookout, Earshot and more. Apps you have not installed add no tools."],
      ["Local", "It runs on your computer and calls each app's own command line. Your AI app sees only what its tools return."],
      ["Setup", "Install it, then add a stdio server with the command soroi-mcp to your AI app, like claude mcp add --scope user soroi-desktop -- soroi-mcp."],
    ],
    icon: mcpIcon,
    systems: "Linux and macOS. The video tools need ffmpeg.",
    dir: "soroi-mcp",
  },
  {
    id: "tidings",
    name: "Tidings",
    job: "Notifications",
    group: "system",
    summary:
      "The popups in the corner and a window with everything you got. Action buttons, progress bars, do not disturb and a switch per app. It replaces dunst or mako.",
    facts: [
      ["History that lasts", "The newest 5000 stay, also after a restart. Filter by app or text, show one again, or delete it."],
      ["Popups", "Timers stop while you point at one. A click opens it, a middle click closes them all."],
      ["Per app", "Show, Silent or Block. Critical ones still show during do not disturb."],
    ],
    icon: tidingsIcon,
    shot: {
      src: tidingsShot,
      alt: "Tidings: four popups in the corner with action buttons and a volume bar, over the window with the notifications grouped by day and the details of the selected one",
      width: 1600,
      height: 1058,
    },
    systems: "Linux on Wayland with layer shell, and macOS with Notification Center",
  },
  {
    id: "headroom",
    name: "Headroom",
    job: "Disk usage",
    group: "system",
    summary:
      "See what fills your disks. It draws a folder or a whole disk as a sunburst: the center is the folder, each ring is one level deeper, and each slice is the space it takes.",
    facts: [
      ["Fast", "Folders are read on several threads. Sizes count like du: hard links once, one filesystem."],
      ["At once", "Every scan is saved, so it opens with the last sizes and scans again in the background."],
      ["Act", "Open an item, copy its path or move it to the trash. The chart updates without a new scan."],
    ],
    icon: headroomIcon,
    shot: {
      src: headroomShot,
      alt: "Headroom: a sunburst of the home folder with the largest folders labelled, and a list of its contents with sizes",
      width: 1360,
      height: 860,
    },
    systems: "Linux and macOS",
  },
  {
    id: "upkeep",
    name: "Upkeep",
    job: "Update manager",
    group: "system",
    summary:
      "It shows what an upgrade changes, and stops you only when a manual step comes first. After the upgrade, it says if you need to reboot or log out.",
    facts: [
      ["Safe", "The check syncs a private copy of the package lists, so it never touches the system's own."],
      ["Arch", "Manual steps from Arch news, conflicts, AUR packages to rebuild and .pacnew files to merge."],
      ["Debian", "On Debian and Ubuntu: removed and held packages, changed config files, security and phased updates."],
      ["After", "One line says what is left: a reboot for a new kernel or libc, a log out for new drivers."],
    ],
    icon: upkeepIcon,
    shot: {
      src: upkeepShot,
      alt: "Upkeep: the packages in the upgrade with old and new versions, and the one manual step to do first",
      width: 1360,
      height: 860,
    },
    systems: "Arch Linux with yay or paru, Debian 12 and newer, Ubuntu 24.04 and newer, and macOS with Homebrew",
  },
  {
    id: "beacon",
    name: "Beacon",
    job: "Launcher",
    group: "desktop",
    summary: "Type to find an app, a command or an answer. It opens in about 60 ms and closes when you are done.",
    facts: [
      ["Apps", "Ranked by how often and how recently you open them. Ctrl+K shows an app's own actions."],
      ["Calculator", "2^10, 20% of 150, 50 + 10% or 15:35 + 01:44. Enter copies the result."],
      ["Claude", "Press Tab and the answer streams into the window. Ask follow-ups in the same field."],
    ],
    icon: beaconIcon,
    shot: {
      src: beaconShot,
      alt: "Beacon: a search field with matching apps and commands listed below it",
      width: 1520,
      height: 1000,
    },
    systems: "Linux on Wayland or X11, and macOS",
  },
  {
    id: "skyline",
    name: "Skyline",
    job: "Status bar",
    group: "desktop",
    summary:
      "The clock, your next event, workspaces, the window title, the tray, network, battery, brightness, notifications, volume and updates. It does what a typical waybar setup does, with no CSS and no scripts to write.",
    facts: [
      ["Click", "Each module opens the right app: Uplink, Earshot, Dayglass, Tidings or Upkeep. Any click can run your own command."],
      ["Tray", "Icons and menus from apps like Slack, Discord and Nextcloud. Tooltips show the day's agenda and details."],
      ["Narrow", "On a small screen, less important modules give up their place first, so nothing overlaps."],
    ],
    icon: skylineIcon,
    shot: {
      src: skylineShot,
      alt: "Skyline: the left half of the bar with the clock, the next event with its open agenda and the workspaces, and the right half with an open tray menu, network, battery, brightness, volume and updates",
      width: 1600,
      height: 940,
    },
    systems: "Linux on Wayland, with workspaces and window titles on Hyprland, and macOS",
  },
  {
    id: "notes",
    name: "Notes",
    job: "Note taking",
    group: "both",
    summary:
      "Opens on a page, ready to type. Every page is saved on your computer, with no account. Connect Soroi in Settings if you want the same pages on the web and on your other computers.",
    facts: [
      ["Markdown", "Headings, lists, quotes and code look right while you type. Paste or drop an image to show it inline."],
      ["Links", "Type [[ to link a page or start a new one. Each page lists the pages that link to it."],
      ["Tasks and dates", "Give a page a date, a check mark or a reminder. It shows in the Dayglass calendar and in the bar."],
      ["Sync", "Off until you connect. A page changed in two places keeps both versions, so nothing is lost."],
    ],
    icon: notesIcon,
    shot: {
      src: notesShot,
      alt: "Notes: the list of pages on the left, and a page with headings, lists, a link to another page, a quote and an image",
      width: 1600,
      height: 1058,
    },
    systems: "Linux and macOS",
    dir: "soroi-notes",
    install: `git clone ${REPO}\ncd soroi-desktop\nscripts/install.sh soroi-notes`,
    web: "notes",
  },
  {
    id: "sheets",
    name: "Sheets",
    job: "Spreadsheet",
    group: "both",
    summary:
      "Sheets with tabs and formulas, saved on your computer with no account. Open a CSV file from your bank or from Excel and start counting. Connect Soroi in Settings if you want the same sheets on the web and on your other computers.",
    facts: [
      ["Formulas", "SUM, AVERAGE, IF, SUMIF, ROUND and 22 more, with references to other tabs. Click or drag across cells while you type a formula to add them."],
      ["Formats and links", "Bold, italic, alignment, euro and percent, and six fill colours. When connected, Share copies a read-only link anyone can open."],
      ["CSV", "Opens CSV, TSV and semicolon files from any program, and saves a tab as CSV."],
      ["Sync", "Off until you connect. A sheet changed in two places keeps both copies, so nothing is lost."],
    ],
    icon: sheetsIcon,
    shot: {
      src: sheetsShot,
      alt: "Sheets: a team budget with four quarters, the totals row selected and its SUM formula in the formula bar",
      width: 1600,
      height: 1058,
    },
    systems: "Linux and macOS",
    dir: "soroi-sheets",
    install: `git clone ${REPO}\ncd soroi-desktop\nscripts/install.sh soroi-sheets`,
    web: "sheets",
  },
  {
    id: "docs",
    name: "Docs",
    job: "Word processor",
    group: "both",
    summary:
      "Documents on real pages, saved on your computer with no account. Open a Word or Markdown file, write, and save it as .docx or PDF. Connect Soroi in Settings if you want the same documents on the web and on your other computers.",
    facts: [
      ["Pages", "A4 or Letter, with page breaks at the same places as in the web app. Headings, lists, quotes, six fonts, sizes, colours and alignment."],
      ["Word and PDF", "Opens .docx files with their headings, lists, tables and images. Saves .docx for Word and a PDF where the text stays text."],
      ["Share", "When connected, Share copies a read-only link anyone can open in the browser."],
      ["Sync", "Off until you connect. A document changed in two places keeps both copies, so nothing is lost."],
    ],
    icon: docsIcon,
    shot: {
      src: docsShot,
      alt: "Docs: an offer on an A4 page with a heading, a right-aligned date, bullet points and a price table, under a toolbar with styles, fonts and alignment",
      width: 1600,
      height: 1058,
    },
    systems: "Linux and macOS",
    dir: "soroi-docs",
    install: `git clone ${REPO}\ncd soroi-desktop\nscripts/install.sh soroi-docs`,
    web: "docs",
  },
  {
    id: "pdf",
    name: "PDF",
    job: "PDF viewer",
    group: "both",
    summary:
      "Opens any PDF, ready to read, search and mark up. Fill in forms, turn, delete and reorder pages, and save over the file or as a new one. Connect Soroi in Settings if you want your PDFs on the web and on your other computers.",
    facts: [
      ["Read", "Thumbnails, zoom, fit the width, go to a page, search with every match marked, and copy text."],
      ["Mark up", "Highlight, draw, add text and notes. Notes stay real PDF notes, so other readers show them."],
      ["Pages and forms", "Drag thumbnails to reorder pages, add pages from another PDF, save chosen pages as a new PDF, and fill in form fields."],
      ["Sync", "Off until you connect. A PDF changed in two places keeps both copies, so nothing is lost."],
    ],
    icon: pdfIcon,
    shot: {
      src: pdfShot,
      alt: "PDF: a lease with a highlighted sentence, an underline, an open note, added text and a filled form, next to the page thumbnails",
      width: 1600,
      height: 1058,
    },
    systems: "Linux and macOS",
    dir: "soroi-pdf",
    install: `git clone ${REPO}\ncd soroi-desktop\nscripts/install.sh soroi-pdf`,
    web: "pdf",
  },
  {
    id: "secrets",
    name: "Secrets",
    job: "Password manager",
    group: "both",
    summary:
      "Logins, API keys, env files and notes, encrypted on your computer before they are saved. It works with no account. It fills only when you ask, in a window that shows the site, and it never submits a form for you.",
    facts: [
      ["Fill on request", "Press Ctrl+Shift+L, the browser button or the menu. Each press fills the next step: username, password, then the one-time code. Only items saved for exactly that site are offered."],
      ["Other windows", "The same shortcut types the next step into a terminal or any other app."],
      ["Commands", "soroi-secrets run fills secret:// values from .env after you approve the command, and prints *** where the output shows a secret."],
      ["Recovery kit", "A PDF with your secret key and recovery code. Daily encrypted backups open with soroi-secrets backup open, with no server."],
    ],
    icon: secretsIcon,
    shot: {
      src: secretsShot,
      alt: "Secrets: a GitHub login with its username, hidden password, one-time code and website",
      width: 1600,
      height: 1024,
    },
    systems: "Linux and macOS",
    dir: "soroi-secrets",
    install: `git clone ${REPO}\ncd soroi-desktop\nscripts/install.sh soroi-secrets`,
    web: "secrets",
  },
  {
    id: "time",
    name: "Time",
    job: "Time tracker",
    group: "both",
    summary:
      "A timer for your hours, in a popover under the bar and in the tray or menu bar. Start it when you start working, with a description and a project. The hours stay on your computer with no account. Connect Soroi in Settings to use the same timer as Soroi Time on the web and in the browser.",
    facts: [
      ["Tray", "A stopwatch in the tray or the menu bar. Its menu stops the timer or starts your last work again, and on macOS the running time shows next to it."],
      ["Popover", "On Linux it opens under the bar like a calendar: type, press Enter, and it closes when you click elsewhere."],
      ["Start again", "The last things you worked on are one click or Ctrl and a number away, in the popover and in the tray menu."],
      ["Today", "Today's entries with their times, and the week's total."],
      ["Shell", "--status prints the running timer for a status bar, and --toggle starts or stops it from a keyboard shortcut."],
    ],
    icon: timeIcon,
    shot: {
      src: timeShot,
      alt: "Time in light and dark: a running timer on Offline mode with Stop, a field to start something else, recent work to start again, and today's entries",
      width: 1600,
      height: 1000,
    },
    systems: "Linux and macOS",
    dir: "soroi-time",
    install: `git clone ${REPO}\ncd soroi-desktop\nscripts/install.sh soroi-time`,
    web: "time",
  },
  {
    id: "photos",
    name: "Photos",
    job: "Photo backup",
    group: "both",
    summary:
      "Backs up the photo folders on your computer to Soroi Photos. Pick Pictures, your camera imports or a NAS folder, and new photos and videos upload by themselves, as they are. It runs in the tray and never deletes anything.",
    facts: [
      ["Originals", "RAW and video included, up to 8 GB per file. The library dates photos without EXIF in your computer's time zone."],
      ["Once per file", "Each file is hashed and checked first, so photos already in the library, trashed ones too, are not sent again."],
      ["Tray", "The tray or menu bar shows the file going up, pause, Sync now and when the last backup finished."],
      ["Shell", "--sync-once runs one backup for scripts and cron, and --status prints the state for a status bar."],
    ],
    icon: photosIcon,
    shot: {
      src: photosShot,
      alt: "Photos in light and dark: a backup uploading 4 of 141 files with a progress bar, two folders to back up, and the files sent lately",
      width: 1600,
      height: 1000,
    },
    systems: "Linux and macOS",
    dir: "soroi-photos",
    install: `git clone ${REPO}\ncd soroi-desktop\nscripts/install.sh soroi-photos`,
    web: "photos",
  },
  {
    id: "chat",
    name: "Chat",
    job: "Team chat",
    group: "both",
    summary:
      "Your personal chats and the channels of all your Soroi workspaces, in a window of their own instead of a browser tab. It needs a Soroi account, because the chats live on the server.",
    facts: [
      ["Live", "New messages, edits, reactions and unread counts show at once. What you send without a connection goes out when it is back, and drafts survive a restart."],
      ["All in one", "One sign-in opens your personal chats and every workspace. Switch at the top of the sidebar, where a number shows what waits in the others."],
      ["Notifications", "For mentions, direct messages and personal chats. On Linux Chat stays in the tray, so they also come while the window is closed. A click opens the chat."],
      ["Keyboard", "Ctrl+K jumps to a channel or a person. Up picks a message, then one key reacts, replies, edits or copies."],
      ["Files", "Drop, paste or pick files up to 50 MB. Pictures open large in the window, GIFs move, and other files open in their own app."],
    ],
    icon: chatIcon,
    shot: {
      src: chatShot,
      alt: "Chat: a design channel with a screenshot, reactions, a numbered list, a file and a quote, next to the channels and direct messages",
      width: 1600,
      height: 1058,
    },
    systems: "Linux and macOS",
    dir: "soroi-chat",
    install: `git clone ${REPO}\ncd soroi-desktop\nscripts/install.sh soroi-chat`,
    web: "chat",
    },
    {
    id: "rove",
    name: "Rove",
    job: "Browser",
    group: "desktop",
    summary:
      "A Chromium browser that keeps ads, trackers and cookie banners out. Chrome extensions work in it, and AI apps can use the same tabs as you.",
    facts: [
      ["Ads", "Ads and trackers are never downloaded. A new tab shows how many Rove blocked, day by day."],
      ["Banners", "Rove answers cookie banners with reject, or with essential only. It never presses accept. Offers that open by themselves are closed."],
      ["YouTube", "Plays videos without ads, skips sponsors and replaces clickbait titles and thumbnails, with data that viewers send to SponsorBlock and DeArrow. You choose what to skip."],
      ["Theme", "Rove takes the colors of your GTK theme, or light and dark from your desktop. Websites get the same choice."],
      ["Translate", "Right-click a page to read it in your language, in place. Its text goes to Google Translate, only after that click."],
      ["Extensions", "Install them from the Chrome Web Store. Rove saves no passwords, so add the password manager you use."],
      ["AI apps", "Connect Claude Code or any app that supports MCP in the settings. A purple ring marks the tabs it uses, and a cursor shows where it reads, clicks and types. It works with your logins, so connect only apps you trust. Disconnect stops it at once."],
      ["Left out", "Google sign-in, sync, the usage reports of Chromium and Safe Browsing. So Rove does not warn about known fake sites."],
    ],
    icon: roveIcon,
    shot: {
      src: roveShot,
      alt: "Rove: a new tab with the number of blocked ads and trackers, and a column of dots for each of the last 30 days",
      width: 1280,
      height: 800,
    },
    systems: "Arch Linux. It brings its own build of Chromium.",
  },
  {
    id: "posts",
    name: "Posts",
    job: "Replies from your brands",
    group: "desktop",
    summary:
      "Your own Claude Code finds threads where one of your brands can help and drafts an answer. You go through them in a small window, and nothing goes out before you press Enter twice.",
    facts: [
      ["Enter", "The first Enter opens the thread in Rove and fills the answer in, so you see it on the page. The second Enter posts it."],
      ["Accounts", "Each brand has its own Rove window with its own logins. Your personal accounts are never in it. Posts checks who is signed in before it reads, fills in or posts, and stops when it cannot tell."],
      ["Networks", "X, Reddit, Hacker News, Bluesky, Instagram and Facebook. Each has its own rules for text from AI, and Hacker News wants none, so write there yourself."],
      ["Every day", "Pick a time and it looks by itself from the tray. A notification says when something waits for you."],
      ["Keyboard", "Arrows move between the threads, E edits, S skips and O opens the thread."],
      ["Web", "The brands, what to look for and everything that was posted are in Soroi Posts. It needs a Soroi account and Claude Code."],
    ],
    icon: postsIcon,
    shot: {
      src: postsShot,
      alt: "Posts in light and dark: a question from Reddit with the drafted answer of one brand, and one from Bluesky with the answer of another",
      width: 1600,
      height: 1000,
    },
    systems: "Arch Linux. It posts through Rove.",
    dir: "soroi-posts",
    web: "posts",
  },
  {
    id: "tether",
    name: "Tether",
    job: "Terminal",
    group: "desktop",
    summary:
      "A fast GPU terminal that works like Kitty: the same shortcuts, the same config syntax and the same protocols, in one small Rust app.",
    facts: [
      ["Fast", "Draws with the GPU through wgpu. The first frame shows in about 60 ms, and long output scrolls as fast as in Kitty."],
      ["Tabs and splits", "Kitty's shortcuts for tabs and splits. The tab bar shows only with two or more tabs."],
      ["Protocols", "The Kitty keyboard protocol and graphics, true colour, OSC 8 links, OSC 52 copy, bracketed paste and synchronized output."],
      ["Keyboard", "Dead keys and compose work, so ~ on an Estonian or German layout types as it should."],
    ],
    icon: tetherIcon,
    shot: {
      src: tetherShot,
      alt: "Tether: Neovim on the left, and on the right a colour and font demo above a test run, in three splits with two tabs",
      width: 1360,
      height: 860,
    },
    systems: "Linux and macOS",
  },
  {
    id: "burrow",
    name: "Burrow",
    job: "File browser",
    group: "desktop",
    summary:
      "Places and drives on the left, the folder in the middle, a preview and the details of what you select on the right. Made for the keyboard.",
    facts: [
      ["Search", "Ctrl+F finds files and folders on the whole system as you type, best match first. Ctrl+Shift+F looks at the text in files too."],
      ["Preview", "Images and text files preview in the side panel. Folders show how many items they hold."],
      ["Safe", "Delete moves to the trash and Ctrl+Z puts it back. A copy never overwrites a file."],
    ],
    icon: burrowIcon,
    shot: {
      src: burrowShot,
      alt: "Burrow: places and drives on the left, a folder of pictures in the middle, and a preview of the selected image on the right",
      width: 1360,
      height: 860,
    },
    systems: "Linux and macOS",
  },
  {
    id: "pinhole",
    name: "Pinhole",
    job: "Image viewer",
    group: "desktop",
    summary:
      "Open one image and flip through the rest of its folder. Zoom at the pointer, drag to pan, and copy the image to the clipboard with one click.",
    facts: [
      ["Copy", "Ctrl+C, the button or a right click. It copies what you see, turned upright, as a PNG."],
      ["Formats", "PNG, JPEG, GIF, WebP, BMP, TIFF and ICO, with moving GIF and WebP images."],
      ["Details", "Camera, lens, exposure and size in a side panel. Move to the trash, full screen and a slideshow."],
      ["Optimize", "Save a smaller copy as JPEG, WebP or PNG, for one image or the whole folder. The originals stay."],
    ],
    icon: pinholeIcon,
    shot: {
      src: pinholeShot,
      alt: "Pinhole: an image of a sunrise over hills fitted to the window, and a strip of thumbnails of the other images in the folder",
      width: 1600,
      height: 1031,
    },
    systems: "Linux and macOS",
  },
  {
    id: "matinee",
    name: "Matinee",
    job: "Video player",
    group: "desktop",
    summary:
      "Plays what mpv plays, in a window that shows only the video. Every file starts where you stopped, and the next episode in the folder starts by itself.",
    facts: [
      ["Formats", "Every common format and codec, http and HLS links, and YouTube through yt-dlp. GPU decoding and HDR tone mapping come from libmpv."],
      ["Subtitles", "Embedded and external, found by name or dropped on the window. Pick the track, set the delay and the size."],
      ["Controls", "Hover the seek bar for a preview. Speed, frame step, an A-B loop, volume up to 150 % and saving a frame."],
      ["Desktop", "Media keys and bars see what plays over MPRIS, and the screen stays on while a video plays."],
    ],
    icon: matineeIcon,
    shot: {
      src: matineeShot,
      alt: "Matinee: a paused video with a subtitle line, the seek bar and the controls over the bottom of the picture",
      width: 1600,
      height: 971,
    },
    systems: "Linux and macOS",
  },
  {
    id: "jukebox",
    name: "Jukebox",
    job: "Music player",
    group: "desktop",
    summary:
      "Play your Spotify music from a small, fast window instead of the big Spotify app. Your playlists, liked songs, search and the queue are one key away, and the sound comes from this computer or any Spotify device you have.",
    facts: [
      ["Play", "Pick a playlist, an album or a song and press Enter. Q puts a song in the queue, D moves the music to another device."],
      ["Mixes", "Your liked songs and playlists, sorted into mixes that fit together. Every song has a score. Play it to the end and it rises, skip it and it falls, and a song with a low score leaves the mix until you want it back."],
      ["Cleaner playlists", "Turn on a switch, and a song you keep skipping leaves that playlist on Spotify. One key puts it back. It is off until you want it."],
      ["New for you", "Songs you do not have yet, from public playlists with the artists you play most. Jukebox picks them on your computer and shows the reason for each one."],
      ["Radio", "Press F on a song. It plays, and then come songs like it that Spotify picks. L on a new one keeps it in your liked songs."],
      ["No Spotify app", "The sound comes from Soloist, Spotify's own player without a window. Jukebox gets it from Spotify, starts it and stops it."],
      ["Your key", "You need Spotify Premium and your own free Spotify key. The first start shows how to make it, step by step."],
      ["Private", "The sign-in, the mixes and the scores stay on your computer. Jukebox talks only to Spotify, with your own key."],
      ["Not Spotify", "Jukebox is not made or approved by Spotify. Music, names and covers come from Spotify, under its terms."],
    ],
    icon: jukeboxIcon,
    shot: {
      src: jukeboxShot,
      alt: "Jukebox: the home page with what played lately, the mixes and the top songs, playlists on the left and the player bar at the bottom",
      width: 1600,
      height: 1058,
    },
    systems: "Linux and macOS. It needs Spotify Premium.",
  },
  {
    id: "swarm",
    name: "Swarm",
    job: "Torrents",
    group: "desktop",
    summary:
      "A torrent client with the basics and none of the clutter. Paste a magnet link, search, and play a video while it still downloads.",
    facts: [
      ["Stream", "Play downloads the video in order and your player starts it at once, with seeking. Pick any installed player or a command."],
      ["Search", "Results come in as you type, from The Pirate Bay, Torrents-CSV, SolidTorrents and the Internet Archive. Add Jackett or Prowlarr for more."],
      ["Add", "Magnet links from the browser, pasted links and dropped .torrent files. Pick the files you want."],
    ],
    icon: swarmIcon,
    shot: {
      src: swarmShot,
      alt: "Swarm: a list of torrents with progress bars and speeds, and the selected series with its files, peers and a Play button",
      width: 1600,
      height: 1058,
    },
    systems: "Linux and macOS",
  },
  {
    id: "viewfinder",
    name: "Viewfinder",
    job: "Screenshots",
    group: "desktop",
    summary:
      "Press one key, select an area, then mark it up or record it. It replaces a grim, slurp and swappy setup and a wf-recorder script with one tool.",
    facts: [
      ["Select", "The screen freezes, so menus stay put. Drag an area, click a window, or press A for the whole screen."],
      ["Mark up", "Arrows, boxes, a pen, text, numbered steps, pixelation and crop. Marks stay editable until you save."],
      ["Record", "30 frames per second, with VAAPI when the GPU has it. Then trim the start and the end."],
    ],
    icon: viewfinderIcon,
    shot: {
      src: viewfinderShot,
      alt: "Viewfinder: a screenshot in the editor with an arrow, boxes, a label and an ellipse, under a bar of drawing tools",
      width: 1600,
      height: 1084,
    },
    systems: "Linux on Hyprland, and macOS",
  },
  {
    id: "latch",
    name: "Latch",
    job: "Lock screen",
    group: "desktop",
    summary:
      "Your wallpaper blurred, a large clock and a quote of the day. A password field fades in when you type. A drop-in for a simple hyprlock setup.",
    facts: [
      ["Compositors", "Hyprland, Sway, river, niri, labwc and others with the session lock protocol."],
      ["Light", "The blurred screen is drawn once a minute and cached."],
      ["Safe", "If Latch crashes, the compositor keeps the session locked."],
      ["Passwords", "On Linux it also opens a password window in the same look when an app needs admin rights."],
    ],
    icon: latchIcon,
    shot: {
      src: latchShot,
      alt: "Latch: a blurred mountain wallpaper with a password field, a quote and a large clock",
      width: 1280,
      height: 720,
    },
    systems: "Linux on Wayland, and macOS",
  },
  {
    id: "backdrop",
    name: "Backdrop",
    job: "Wallpapers",
    group: "desktop",
    summary:
      "Pick a wallpaper and watch it grow over the old one. Backdrop comes with 8 pictures and 2 sets that change with the time of day. It draws the wallpaper itself, on Hyprland, Sway, niri and others.",
    facts: [
      ["Picture", "One wallpaper that stays on. A change plays grow, wave, wipe or fade."],
      ["By hour", "Name the files by hour, like 07-sunrise.jpg, and each image starts at its hour."],
      ["Cycle", "Any other folder cycles through its images, every 5 minutes up to once a day."],
    ],
    icon: backdropIcon,
    systems: "Linux on Wayland, and macOS",
  },
];

export const appDir = (app: DesktopApp) => app.dir ?? app.id;

export const sharedLanding = (app: DesktopApp) => app.web && `https://${app.web}.soroi.dev/?about=1#download`;

/** The released version, or undefined for an app without a package. */
export const appVersion = (app: DesktopApp) => (versions as Record<string, string | undefined>)[appDir(app)];

/** True when the app's current release has a .deb. */
export const appHasDeb = (app: DesktopApp) => appVersion(app) !== undefined && debs.includes(appDir(app));

/** True when a release wrote the app's Homebrew formula, so `brew install` finds it. */
export const appHasBrew = (app: DesktopApp) => brews.includes(appDir(app));

export const runsOnMac = (app: DesktopApp) => app.systems.includes("macOS");

export const SETUP_VERSION = versions["soroi-setup"];
export const MCP_VERSION = versions["soroi-mcp"];
