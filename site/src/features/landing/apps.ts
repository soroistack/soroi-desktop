import beaconIcon from "~/assets/icons/beacon.svg";
import dayglassIcon from "~/assets/icons/dayglass.svg";
import earshotIcon from "~/assets/icons/earshot.svg";
import lookoutIcon from "~/assets/icons/lookout.svg";
import upkeepIcon from "~/assets/icons/upkeep.svg";
import uplinkIcon from "~/assets/icons/uplink.svg";
import beaconShot from "~/assets/screenshots/beacon.png";
import dayglassShot from "~/assets/screenshots/dayglass.png";
import earshotShot from "~/assets/screenshots/earshot.png";
import lookoutShot from "~/assets/screenshots/lookout.png";
import upkeepShot from "~/assets/screenshots/upkeep.png";
import uplinkShot from "~/assets/screenshots/uplink.png";

export type DesktopApp = {
  id: string;
  name: string;
  job: string;
  summary: string;
  facts: [string, string][];
  icon: string;
  shot: { src: string; alt: string; width: number; height: number };
  systems: string;
};

export const APPS: DesktopApp[] = [
  {
    id: "lookout",
    name: "Lookout",
    job: "System monitor",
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
    systems: "Linux and macOS",
  },
  {
    id: "uplink",
    name: "Uplink",
    job: "Network manager",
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
    systems: "Linux with NetworkManager",
  },
  {
    id: "earshot",
    name: "Earshot",
    job: "Volume control",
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
    systems: "Linux with PipeWire or PulseAudio",
  },
  {
    id: "dayglass",
    name: "Dayglass",
    job: "Calendar popover",
    summary:
      "Click the clock in your bar, or Dayglass in the macOS menu bar, and a month grid with the day's agenda drops down. Google Calendar works with one pasted link, with no sign-in.",
    facts: [
      ["Feeds", "Google, Outlook, iCloud, Fastmail, Proton and any other iCal feed."],
      ["Bar", "dayglass --waybar puts the next event in waybar, with today and tomorrow in the tooltip."],
      ["Offline", "Every feed is cached, so it opens at once and syncs in the background every 10 minutes."],
    ],
    icon: dayglassIcon,
    shot: {
      src: dayglassShot,
      alt: "Dayglass: a month grid with a dot per calendar on each day, and the selected day's events below it",
      width: 800,
      height: 1400,
    },
    systems: "Linux with waybar, and macOS in the menu bar",
  },
  {
    id: "upkeep",
    name: "Upkeep",
    job: "Update manager",
    summary:
      "Before you run pacman -Syu, it shows what the upgrade changes and which parts need you: a news post to read, a question pacman will ask, an AUR package to rebuild, a restart after.",
    facts: [
      ["Safe", "The check syncs a temporary copy of the package databases, so it never causes a partial upgrade."],
      ["Before", "Arch news, dropped libraries that AUR packages need, replaced packages, conflicts and disk space."],
      ["After", "A restart for a new kernel, a log out for new drivers, and .pacnew files to merge."],
    ],
    icon: upkeepIcon,
    shot: {
      src: upkeepShot,
      alt: "Upkeep: the packages in the upgrade with old and new versions, and a side panel with the items that need attention",
      width: 1360,
      height: 860,
    },
    systems: "Arch Linux, with yay or paru for the AUR",
  },
  {
    id: "beacon",
    name: "Beacon",
    job: "Launcher",
    summary:
      "Type to find an app, a command or an answer. It opens in about 60 ms and closes when you are done.",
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
    systems: "Linux on Wayland or X11",
  },
];
