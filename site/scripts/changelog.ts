// Writes the changes of every app release for the app pages, from the conventional commits.
// A release holds the feat, fix and perf commits that touch apps/<app>/ after the app's previous tag.
// release.sh runs it before it tags, with the app and the new version: HEAD is that release then.
// Run: node site/scripts/changelog.ts [<app> <version>]
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

type Change = { kind: "new" | "fix"; text: string };
type Release = { version: string; date: string; changes: Change[] };

const root = join(import.meta.dirname, "..", "..");
const out = join(root, "site/src/features/landing/changelog.json");
const [pendingApp, pendingVersion] = process.argv.slice(2);

const git = (...args: string[]) => execFileSync("git", args, { cwd: root, encoding: "utf8" }).trim();

const apps = readdirSync(join(root, "apps"))
  .filter((name) => existsSync(join(root, "apps", name, "Cargo.toml")))
  .sort();

// Short names like "notes" or "time" are plain words too, so only these names mark an app.
const OWN_NAMES = apps.filter((app) => !app.startsWith("soroi-")).concat("dispatch");
// Soroi web apps, named after "soroi" in commits: "soroi errors".
const SOROI_APPS = ["account", "calendar", "chat", "desktop", "docs", "errors", "files", "notes", "photos",
  "sheets", "split", "sync", "time", "secrets"];

// Commit subjects are lower case. These words keep their own case on the page.
const CASE: Record<string, string> = {
  macos: "macOS", gtk: "GTK", qt: "Qt", aur: "AUR", mcp: "MCP", kde: "KDE", gnome: "GNOME", x11: "X11",
  networkmanager: "NetworkManager", ssh: "SSH", exif: "EXIF", ddc: "DDC", tlp: "TLP", "wi-fi": "Wi-Fi",
  wifi: "Wi-Fi", vpn: "VPN", json: "JSON", csv: "CSV", tsv: "TSV", pdf: "PDF", url: "URL", urls: "URLs",
  ui: "UI", api: "API", ical: "iCal", github: "GitHub", openssh: "OpenSSH", openpam: "OpenPAM", pam: "PAM",
  xdg: "XDG", html: "HTML", ods: "ODS", xlsx: "XLSX", docx: "DOCX", zip: "ZIP", dmg: "DMG", "2fa": "2FA",
  rpm: "RPM", gpu: "GPU", cpu: "CPU", usb: "USB", bluez: "BlueZ", pipewire: "PipeWire", coregraphics:
  "CoreGraphics", cli: "CLI", pgup: "PgUp", pgdn: "PgDn", ctrl: "Ctrl", alt: "Alt", shift: "Shift", enter: "Enter",
};
const CAPITALS = [
  ...OWN_NAMES, "soroi", "linux", "rust", "finder", "hyprland", "hyprlock", "wayland", "waybar", "dunst",
  "vicinae", "nautilus", "debian", "ubuntu", "homebrew", "claude", "google", "sway", "niri", "mailpit",
  "geist", "atkinson", "nord", "bluetooth", "awww",
];
const capitalize = (word: string) => word.charAt(0).toUpperCase() + word.slice(1);
const WORDS: Record<string, string> = {
  ...Object.fromEntries(CAPITALS.map((word) => [word, capitalize(word)])),
  ...CASE,
};
const PHRASES: [RegExp, string][] = [
  [/\bclaude code\b/g, "Claude Code"],
  [/\bclaude in chrome\b/g, "Claude in Chrome"],
  [/\bcore audio\b/g, "Core Audio"],
  [new RegExp(`\\bsoroi (${SOROI_APPS.join("|")})\\b`, "g"), "soroi $1!"],
];

function properCase(text: string) {
  let result = text;
  for (const [pattern, replacement] of PHRASES) result = result.replace(pattern, replacement);
  // "soroi errors!" marks a Soroi app name. Host names like apt.soroi.dev keep their case.
  result = result
    .replace(/[\w.-]+/g, (token) => {
      if (/\w\.\w/.test(token)) return token;
      const word = token.replace(/\.$/, "");
      return (WORDS[word] ?? word) + token.slice(word.length);
    })
    .replace(/\b(\w+)!/g, (_, word: string) => capitalize(word));
  return capitalize(result);
}

const SUBJECT = /^(feat|fix|perf)(\([^)]*\))?!?:\s*(.+)$/;

const names = (subject: string) => OWN_NAMES.filter((name) => new RegExp(`\\b${name}\\b`).test(subject));

function changes(range: string, app: string): Change[] {
  const own = app.replace(/^soroi-/, "");
  const subjects = git("log", "--no-merges", "--format=%s", range, "--", `apps/${app}`);
  const seen = new Set<string>();
  const list: Change[] = [];
  for (const subject of subjects.split("\n").filter(Boolean)) {
    const match = SUBJECT.exec(subject);
    if (!match) continue;
    // A commit for another app that only touches this app's shared files, like a theme change.
    const [, type = "", , subjectText = ""] = match;
    const named = names(subjectText);
    if (named.length > 0 && !named.includes(own)) continue;
    // Drops task ids like (KAA-50) and the (WIP) mark.
    const text = properCase(subjectText.replace(/\s*\((?:[A-Z]+-\d+|WIP)\)/g, "").trim());
    if (!text || seen.has(text)) continue;
    seen.add(text);
    list.push({ kind: type === "feat" ? "new" : "fix", text });
  }
  return list;
}

const data: Record<string, Release[]> = {};
for (const app of apps) {
  const tags = git("tag", "-l", `${app}-v*`, "--sort=v:refname").split("\n").filter(Boolean);
  const points = tags.map((tag) => ({
    ref: tag,
    version: tag.slice(app.length + 2),
    date: git("log", "-1", "--format=%cs", tag),
  }));
  if (app === pendingApp && pendingVersion && !tags.includes(`${app}-v${pendingVersion}`)) {
    points.push({ ref: "HEAD", version: pendingVersion, date: new Date().toISOString().slice(0, 10) });
  }
  const releases = points.map((point, i) => {
    const previous = points[i - 1];
    const range = previous ? `${previous.ref}..${point.ref}` : point.ref;
    return { version: point.version, date: point.date, changes: changes(range, app) };
  });
  if (releases.length > 0) data[app] = releases.reverse();
}

writeFileSync(out, `${JSON.stringify(data, null, 2)}\n`);
