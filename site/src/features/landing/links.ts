export const REPO = "https://github.com/soroistack/soroi-desktop";
export const SOROI = "https://soroi.dev";

export const INSTALL = [
  {
    id: "arch",
    label: "Arch Linux",
    note: "Prebuilt, from the AUR. Leave out the ones you do not need. Without -bin, each one builds from source.",
    command: "yay -S soroi-{lookout,uplink,earshot}-bin \\\n  soroi-{dayglass,upkeep,beacon}-bin",
  },
  {
    id: "brew",
    label: "macOS",
    note: "Homebrew, prebuilt. Lookout and Dayglass run on macOS. The services line puts Dayglass in the menu bar at every login.",
    command: "brew tap soroistack/soroi-desktop \\\n  https://github.com/soroistack/soroi-desktop\nbrew install lookout dayglass\nbrew services start dayglass",
  },
  {
    id: "source",
    label: "From source",
    note: "Needs Rust 1.88 or newer. It installs the binary, the desktop file and the icons for your user.",
    command: `git clone ${REPO}\ncd soroi-desktop\nscripts/install.sh lookout`,
  },
] as const;

export const THEMES = [
  { name: "Rosé Pine", colors: ["#191724", "#c4a7e7", "#9ccfd8", "#eb6f92", "#f6c177"] },
  { name: "Rosé Pine Moon", colors: ["#232136", "#c4a7e7", "#9ccfd8", "#eb6f92", "#f6c177"] },
  { name: "Rosé Pine Dawn", colors: ["#faf4ed", "#907aa9", "#56949f", "#b4637a", "#ea9d34"] },
  { name: "Catppuccin Mocha", colors: ["#181825", "#cba6f7", "#94e2d5", "#f38ba8", "#f9e2af"] },
  { name: "Catppuccin Latte", colors: ["#e6e9ef", "#8839ef", "#179299", "#d20f39", "#df8e1d"] },
  { name: "Tokyo Night", colors: ["#16161e", "#bb9af7", "#7dcfff", "#f7768e", "#e0af68"] },
  { name: "Gruvbox Dark", colors: ["#1d2021", "#d3869b", "#8ec07c", "#fb4934", "#fabd2f"] },
  { name: "Nord", colors: ["#2e3440", "#b48ead", "#88c0d0", "#bf616a", "#ebcb8b"] },
  { name: "Dracula", colors: ["#21222c", "#bd93f9", "#8be9fd", "#ff5555", "#f1fa8c"] },
];
