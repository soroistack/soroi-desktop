const POINTS: [string, string][] = [
  ["macOS", "Dayglass and Lookout come from Homebrew. Dayglass lives in the menu bar, with no Dock icon."],
  ["Your data", "The calendar keeps its events on your computer, on both systems. Notes does the same on Linux."],
  ["Linux", "Every app runs on Linux. The system tools drive Linux parts: NetworkManager, PipeWire, sysfs, pacman and apt."],
  ["Packages", "Arch from the AUR. Debian 12 and 13 and Ubuntu 24.04 and newer from .deb packages, which apt installs with their dependencies."],
  ["Wayland", "Latch and Backdrop need a Wayland compositor. Lineup and Viewfinder need Hyprland."],
];

export function Platforms() {
  return (
    <section id="platforms" className="scroll-mt-8 border-y border-hl-low">
      <div className="mx-auto grid max-w-6xl grid-cols-1 gap-12 px-4 py-20 sm:px-6 lg:grid-cols-12 lg:gap-16">
        <div className="lg:col-span-5">
          <h2 className="text-3xl font-bold tracking-tight">Linux and macOS</h2>
          <p className="mt-4 max-w-xl text-lg leading-relaxed text-pretty text-subtle">
            Each app runs where it makes sense. Your calendar belongs on every computer you use. A network manager for
            NetworkManager only makes sense on Linux.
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
