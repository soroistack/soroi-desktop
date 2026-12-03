const POINTS: [string, string][] = [
  ["macOS", "Every app runs on macOS too, from Homebrew. The system tools use the macOS parts: Core Audio, pmset, networksetup and defaults."],
  ["Your data", "The calendar keeps its events and Notes its pages on your computer, on both systems."],
  ["Linux", "The system tools drive Linux parts: NetworkManager, PipeWire, sysfs, pacman and apt."],
  ["Packages", "Arch from the AUR. Debian 12 and 13 and Ubuntu 24.04 and newer from .deb packages, which apt installs with their dependencies."],
  ["Wayland", "On Linux, Latch and Backdrop need a Wayland compositor. Lineup and Viewfinder need Hyprland."],
];

export function Platforms() {
  return (
    <section id="platforms" className="scroll-mt-8 border-y border-hl-low">
      <div className="mx-auto grid max-w-6xl grid-cols-1 gap-12 px-4 py-20 sm:px-6 lg:grid-cols-12 lg:gap-16">
        <div className="lg:col-span-5">
          <h2 className="text-3xl font-bold tracking-tight">Linux and macOS</h2>
          <p className="mt-4 max-w-xl text-lg leading-relaxed text-pretty text-subtle">
            Every app runs on both systems. On each one it drives that system's own parts, so the network manager
            uses NetworkManager on Linux and networksetup on macOS.
          </p>
        </div>
        <dl className="divide-y divide-hl-low border-y border-hl-low lg:col-span-7">
          {POINTS.map(([label, text]) => (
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
