import type { AurHelper } from "./aur-helper";
import { type DesktopApp, APPS, appDir, appHasBrew, appHasDeb, appVersion, runsOnMac } from "./apps";
import { APT_REPO, REPO, SITE } from "./links";

export type InstallMethod = { id: string; label: string; note: string; command: string | null };

const PER_LINE = 2;

// install.sh cannot install these to ~/.local: they need files that only root can write, or the
// package manager. Its --deb mode installs them as packages. Posts, Rove and Twofold are packaged for Arch only.
const ARCH_ONLY = ["posts", "rove", "twofold"];
const ROOT_OR_ARCH = ["latch", "posts", "rove", "standby", "twofold", "upkeep"];

// soroi-setup does not know the apps that are for Arch only.
const inSetup = (app: DesktopApp) => appVersion(app) !== undefined && !ARCH_ONLY.includes(app.id);

// Long package lists span lines with a trailing backslash.
function wrap(start: string, words: string[]) {
  const lines: string[] = [];
  for (let i = 0; i < words.length; i += PER_LINE) lines.push(words.slice(i, i + PER_LINE).join(" "));
  return `${start} ${lines.join(" \\\n")}`;
}

function names(apps: DesktopApp[]) {
  const list = apps.map((app) => app.name);
  return list.length > 1 ? `${list.slice(0, -1).join(", ")} and ${list.at(-1)}` : (list[0] ?? "");
}

/** The commands that install the picked apps, one per way to install. */
// Adds the signed Soroi apt repository. After that, apt installs and upgrades the apps.
const APT_SETUP = [
  `curl -fsSL ${APT_REPO}/soroi.gpg | \\\n  sudo tee /usr/share/keyrings/soroi-archive-keyring.gpg >/dev/null`,
  `curl -fsSL ${APT_REPO}/soroi.sources | \\\n  sudo tee /etc/apt/sources.list.d/soroi.sources >/dev/null`,
  "sudo apt update",
].join("\n");

function debPackage(app: DesktopApp) {
  return `soroi-${appDir(app).replace(/^soroi-/, "")}`;
}

export function installMethods(picked: ReadonlySet<string>, helper: AurHelper): InstallMethod[] {
  const apps = APPS.filter((app) => picked.has(app.id));
  const packaged = apps.filter((app) => appVersion(app));
  const unpackaged = apps.filter((app) => !appVersion(app));
  const mac = apps.filter(appHasBrew);
  const noBrew = apps.filter((app) => !appHasBrew(app) && runsOnMac(app));
  const setup = apps.filter(inSetup);
  const fromSource = unpackaged.length > 0 ? ` ${names(unpackaged)} has no package yet, so it installs from source.` : "";
  const portable = packaged.filter((app) => !ROOT_OR_ARCH.includes(app.id));
  const left = apps.filter((app) => !portable.includes(app));
  const everyPackage = setup.length === APPS.filter(inSetup).length;
  const debs = packaged.filter(appHasDeb);
  const noDeb = packaged.filter((app) => !appHasDeb(app));
  const hyprland = debs.filter((app) => app.systems.includes("Hyprland"));

  return [
    {
      id: "arch",
      label: "Arch Linux",
      note: `Prebuilt, from the AUR. Leave out -bin to build from source.${fromSource}`,
      command: packaged.length > 0 ? wrap(`${helper} -S`, packaged.map((app) => `soroi-${app.id}-bin`)) : null,
    },
    {
      id: "debian",
      label: "Debian and Ubuntu",
      note: `For Debian 12 and 13 and Ubuntu 24.04 and newer, on x86_64. It adds the signed Soroi apt repository, so sudo apt upgrade updates the apps with the rest of your system.${
        hyprland.length > 0 ? ` ${names(hyprland)} need${hyprland.length > 1 ? "" : "s"} Hyprland, which Debian and Ubuntu do not package.` : ""
      }${noDeb.length > 0 ? ` ${names(noDeb)} ha${noDeb.length > 1 ? "ve" : "s"} no .deb yet.` : ""}${fromSource}`,
      command:
        debs.length > 0
          ? `${APT_SETUP}\n${wrap(`sudo apt install${debs.length > PER_LINE ? " \\\n " : ""}`, debs.map(debPackage))}`
          : null,
    },
    {
      id: "setup",
      label: "Setup",
      note: `Installs your picks, adds their autostart and shortcuts to your desktop, and sets one theme. It shows the plan and asks first.${fromSource}`,
      command:
        setup.length > 0
          ? `${helper} -S soroi-setup-bin\nsoroi-setup ${everyPackage ? "--all" : `--apps ${setup.map((app) => app.id).join(",")}`}`
          : null,
    },
    {
      id: "linux",
      label: "Any Linux",
      note: `For x86_64 with glibc 2.43 or newer, for example Ubuntu 26.04 and Fedora 44. On Debian and on Ubuntu 24.04, use the Debian and Ubuntu tab. It checks the checksums, needs no root and installs to ~/.local.${
        left.length > 0 ? ` It leaves out ${names(left)}.` : ""
      }`,
      command:
        portable.length > 0 ? wrap(`curl -fsSL ${SITE}/install.sh | sh -s --${portable.length > PER_LINE ? " \\\n " : ""}`, portable.map((app) => app.id)) : null,
    },
    {
      id: "brew",
      label: "macOS",
      note:
        mac.length > 0
          ? `Homebrew, prebuilt.${noBrew.length > 0 ? ` ${names(noBrew)} ha${noBrew.length > 1 ? "ve" : "s"} no Homebrew formula until ${noBrew.length > 1 ? "their" : "its"} next release. Use From source.` : ""}${
              mac.some((app) => app.id === "dayglass") ? " The services line puts Dayglass in the menu bar at every login." : ""
            }`
          : noBrew.length > 0
            ? `${names(noBrew)} ha${noBrew.length > 1 ? "ve" : "s"} no Homebrew formula until ${noBrew.length > 1 ? "their" : "its"} next release. Use From source.`
            : "Pick an app to see its command.",
      command:
        mac.length > 0
          ? [
              `brew tap soroistack/soroi-desktop \\\n  ${REPO}`,
              `brew install ${mac.map(appDir).join(" ")}`,
              ...(mac.some((app) => app.id === "dayglass") ? ["brew services start dayglass"] : []),
            ].join("\n")
          : null,
    },
    {
      id: "source",
      label: "From source",
      note: "Needs Rust 1.88 or newer. It installs the binaries, the desktop files and the icons for your user.",
      command:
        apps.length > 0
          ? `git clone ${REPO}\ncd soroi-desktop\n${
              apps.length === 1
                ? `scripts/install.sh ${apps.map(appDir).join("")}`
                : `${wrap("for app in", apps.map(appDir))}; do \\\n  scripts/install.sh $app; done`
            }`
          : null,
    },
  ];
}
