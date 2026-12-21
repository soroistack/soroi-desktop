import { SETUP_VERSION } from "./apps";
import { useAurHelper } from "./aur-helper";
import { AurSwitch } from "./AurSwitch";
import { Command } from "./Command";
import { FactList } from "./FactList";
import { SITE } from "./links";
import { Section } from "./Section";

const STEPS: [string, string][] = [
  ["Desktop", "It detects Hyprland, Sway, i3, niri, GNOME or KDE Plasma, and leaves out apps that cannot run there."],
  ["Install", "It installs the apps you choose: from the AUR on Arch, from the Soroi apt repository on Debian and Ubuntu, or from a checkout of the source anywhere else."],
  ["Wire up", "It adds autostart, shortcuts and window rules to your desktop's own config, and never doubles what you have."],
  ["Theme", "It sets one theme in every app. Run it again at any time: it skips what is done."],
];

export function Setup() {
  const helper = useAurHelper();
  return (
    <Section
      id="setup"
      title="One command for a fresh desktop"
      text={<p>soroi-setup asks what you want, shows the plan, and changes nothing before you say yes.</p>}
    >
      <div className="flex flex-col gap-6">
        <div>
          <div className="flex items-center justify-between gap-4 pb-2">
            <h3 className="font-medium">Arch Linux</h3>
            <AurSwitch />
          </div>
          <Command text={`${helper} -S soroi-setup-bin\nsoroi-setup`} />
        </div>
        <div>
          <h3 className="pb-2 font-medium">Debian and Ubuntu</h3>
          <Command text={`curl -fsSL ${SITE}/install.sh | sh -s -- --deb soroi-setup\nsoroi-setup`} />
        </div>
        <p className="text-sm text-fg-subtle">Version {SETUP_VERSION}. soroi-setup --dry-run only shows the plan.</p>
        <FactList facts={STEPS} />
      </div>
    </Section>
  );
}
