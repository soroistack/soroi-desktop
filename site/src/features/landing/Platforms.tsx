import { FactList } from "./FactList";
import { Section } from "./Section";

const POINTS: [string, string][] = [
  ["macOS", "Every app but Rove runs on macOS too, from Homebrew. The system tools use the macOS parts: Core Audio, pmset, networksetup and defaults."],
  ["Your data", "The calendar keeps its events and Notes its pages on your computer, on both systems."],
  ["Linux", "The system tools drive Linux parts: NetworkManager, PipeWire, sysfs, pacman and apt."],
  ["Packages", "Arch from the AUR. Debian 12 and 13 and Ubuntu 24.04 and newer from .deb packages, which apt installs with their dependencies."],
  ["Wayland", "On Linux, Latch and Backdrop need a Wayland compositor. Lineup and Viewfinder need Hyprland."],
];

export function Platforms() {
  return (
    <Section
      id="platforms"
      title="Linux and macOS"
      text={
        <p>
          Every app but Rove runs on both systems. On each one it drives that system's own parts, so the network manager uses
          NetworkManager on Linux and networksetup on macOS.
        </p>
      }
    >
      <FactList facts={POINTS} />
    </Section>
  );
}
