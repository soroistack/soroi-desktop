import { SETUP_VERSION } from "./apps";
import { useAurHelper } from "./aur-helper";
import { AurSwitch } from "./AurSwitch";
import { Command } from "./Command";
import { SITE } from "./links";

const STEPS: [string, string][] = [
  ["Desktop", "It detects Hyprland, Sway, i3, niri, GNOME or KDE Plasma, and leaves out apps that cannot run there."],
  ["Install", "It installs the apps you choose: from the AUR on Arch, from the Soroi apt repository on Debian and Ubuntu, or from a checkout of the source anywhere else."],
  ["Wire up", "It adds autostart, shortcuts and window rules to your desktop's own config, and never doubles what you have."],
  ["Theme", "It sets one theme in every app. Run it again at any time: it skips what is done."],
];

export function Setup() {
  const helper = useAurHelper();
  return (
    <section id="setup" className="scroll-mt-8 border-t border-hl-low">
      <div className="mx-auto grid max-w-6xl grid-cols-1 gap-12 px-4 py-20 sm:px-6 lg:grid-cols-12 lg:gap-16">
        <div className="min-w-0 lg:col-span-5">
          <h2 className="text-3xl font-bold tracking-tight">One command for a fresh desktop</h2>
          <p className="mt-4 max-w-xl text-lg leading-relaxed text-pretty text-subtle">
            soroi-setup asks what you want, shows the plan, and changes nothing before you say yes.
          </p>
          <div className="mt-8">
            <Command text={`${helper} -S soroi-setup-bin\nsoroi-setup`} />
          </div>
          <div className="mt-3 flex items-start justify-between gap-4">
            <p className="font-mono text-xs text-muted">soroi-setup {SETUP_VERSION} · soroi-setup --dry-run only shows the plan</p>
            <AurSwitch />
          </div>
          <h3 className="mt-8 mb-2 font-mono text-sm text-iris">Debian and Ubuntu</h3>
          <Command text={`curl -fsSL ${SITE}/install.sh | sh -s -- --deb soroi-setup\nsoroi-setup`} />
        </div>
        <dl className="divide-y divide-hl-low border-y border-hl-low lg:col-span-7">
          {STEPS.map(([label, text]) => (
            <div key={label} className="flex gap-5 py-5">
              <dt className="w-24 shrink-0 pt-0.5 font-mono text-sm text-iris">{label}</dt>
              <dd className="leading-relaxed text-subtle">{text}</dd>
            </div>
          ))}
        </dl>
      </div>
    </section>
  );
}
