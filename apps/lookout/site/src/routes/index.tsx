import { useState } from "react";
import { createFileRoute } from "@tanstack/react-router";

import processesShot from "~/assets/screenshots/processes.png";
import treeShot from "~/assets/screenshots/tree.png";

export const Route = createFileRoute("/")({ component: Home });

const REPO = "https://github.com/soroistack/soroi-desktop";

const INSTALL = [
  {
    id: "arch",
    label: "Arch Linux",
    note: "Prebuilt, from the AUR. The soroi-lookout package builds from source instead.",
    command: "yay -S soroi-lookout-bin",
  },
  {
    id: "brew",
    label: "Homebrew",
    note: "macOS and Linux. Prebuilt, so no Rust toolchain is needed.",
    command: "brew tap soroistack/soroi-desktop https://github.com/soroistack/soroi-desktop\nbrew install lookout",
  },
  {
    id: "cargo",
    label: "Cargo",
    note: "Builds from source on any platform with a current Rust.",
    command: "cargo install --git https://github.com/soroistack/soroi-desktop lookout",
  },
] as const;

const FACTS: [string, string][] = [
  ["Filter", "Press / and type part of a name, a command line, a folder, a user or a PID."],
  ["Folder", "Your processes show the folder they run in, so a dev server you forgot shows its project."],
  ["Sort", "Click a column. The busiest rows get a short meter next to the number."],
  ["Tree", "Press Tab to group processes by app and service, yours first. Each group shows its total CPU and memory."],
  ["Stop", "Del sends SIGTERM, Shift+Del sends SIGKILL. Both ask first and report the result."],
  ["Cores", "One bar per core over three minutes of CPU history. Memory, swap and load cards fill up to their level."],
  ["Cost", "Around 3% of one core. It samples every 1.5 seconds and redraws only on change."],
  ["Systems", "Linux on Wayland or X11, and macOS on Apple silicon or Intel."],
];

const KEYS: [string[], string][] = [
  [["/"], "Filter"],
  [["↑", "↓"], "Select a process"],
  [["Del"], "Terminate the selected process"],
  [["Shift", "Del"], "Kill it"],
  [["Tab"], "List or tree"],
  [["Space"], "Pause the list"],
  [["Esc"], "Clear the filter, then the selection"],
  [["Ctrl", "F"], "Filter"],
];

const THEMES = [
  { name: "Rosé Pine", colors: ["#191724", "#c4a7e7", "#9ccfd8", "#eb6f92", "#f6c177"] },
  { name: "Rosé Pine Moon", colors: ["#232136", "#c4a7e7", "#9ccfd8", "#eb6f92", "#f6c177"] },
  { name: "Rosé Pine Dawn", colors: ["#faf4ed", "#907aa9", "#56949f", "#b4637a", "#ea9d34"] },
  { name: "Catppuccin Mocha", colors: ["#181825", "#cba6f7", "#94e2d5", "#f38ba8", "#f9e2af"] },
  { name: "Catppuccin Latte", colors: ["#e6e9ef", "#8839ef", "#179299", "#d20f39", "#df8e1d"] },
  { name: "Tokyo Night", colors: ["#16161e", "#bb9af7", "#7dcfff", "#f7768e", "#e0af68"] },
  { name: "Gruvbox Dark", colors: ["#1d2021", "#d3869b", "#8ec07c", "#fb4934", "#fabd2f"] },
  { name: "Nord", colors: ["#242933", "#88c0d0", "#8fbcbb", "#bf616a", "#ebcb8b"] },
  { name: "Dracula", colors: ["#21222c", "#bd93f9", "#8be9fd", "#ff5555", "#f1fa8c"] },
];

function Home() {
  return (
    <div className="min-h-dvh bg-base font-sans">
      <Nav />
      <main>
        <Hero />
        <Facts />
        <Themes />
        <Keys />
      </main>
      <Footer />
    </div>
  );
}

function Nav() {
  return (
    <header className="mx-auto flex max-w-6xl items-center justify-between px-6 py-6">
      <a href="/" className="flex items-center gap-3 rounded-lg focus-visible:outline-2 focus-visible:outline-iris">
        <img src="/favicon.svg" alt="" className="size-8" />
        <span className="text-lg font-bold tracking-tight">Lookout</span>
      </a>
      <nav className="flex items-center gap-1 text-sm font-semibold text-subtle">
        <a href="#keys" className="hidden rounded-lg px-3 py-2 hover:bg-hl-low hover:text-text focus-visible:outline-2 focus-visible:outline-iris sm:block">
          Keys
        </a>
        <a
          href={REPO}
          className="ml-2 flex items-center gap-2 rounded-lg border border-hl-med bg-overlay px-3 py-2 text-text hover:bg-hl-med focus-visible:outline-2 focus-visible:outline-iris"
        >
          <GitHubIcon />
          Source
        </a>
      </nav>
    </header>
  );
}

function Hero() {
  return (
    <section className="mx-auto max-w-6xl px-6 pt-10 pb-20 sm:pt-16">
      <div className="grid grid-cols-1 gap-12 lg:grid-cols-2 lg:items-center">
        <div>
          <h1 className="text-5xl leading-tight font-bold tracking-tight sm:text-6xl">htop, in a window.</h1>
          <p className="mt-6 max-w-xl text-lg leading-relaxed text-subtle text-pretty">
            Lookout is a system monitor for Linux and macOS. It shows each CPU core, memory, swap and load, and lists
            every process so you can find the one that misbehaves and stop it.
          </p>
          <p className="mt-6 font-mono text-xs text-muted">Free · MIT license · Rust</p>
        </div>
        <InstallTabs />
      </div>
      <Shot src={processesShot} alt="Lookout in Rosé Pine: a bar per CPU core, memory, swap, load average and the process list with the folder of each process" className="mt-16" priority />
    </section>
  );
}

function InstallTabs() {
  const [active, setActive] = useState<(typeof INSTALL)[number]["id"]>("arch");
  const current = INSTALL.find((i) => i.id === active) ?? INSTALL[0];
  return (
    <div id="install" className="min-w-0 rounded-2xl bg-surface p-2 shadow-window ring-1 ring-hl-med">
      <div role="tablist" aria-label="Install with" className="flex gap-1 p-1">
        {INSTALL.map((i) => (
          <button
            key={i.id}
            role="tab"
            aria-selected={i.id === active}
            onClick={() => setActive(i.id)}
            className={`rounded-lg px-3 py-1.5 text-sm font-semibold transition-colors focus-visible:outline-2 focus-visible:outline-iris ${
              i.id === active ? "bg-iris/15 text-iris" : "text-subtle hover:text-text"
            }`}
          >
            {i.label}
          </button>
        ))}
      </div>
      <Command text={current.command} />
      <p className="px-3 pt-1 pb-2 text-xs font-medium text-muted">{current.note}</p>
    </div>
  );
}

function Command({ text }: { text: string }) {
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    await navigator.clipboard.writeText(text);
    setCopied(true);
    setTimeout(() => setCopied(false), 1600);
  };
  return (
    <div className="relative mt-1 rounded-xl bg-base px-4 py-3.5 pr-20 ring-1 ring-hl-low">
      <pre className="overflow-x-auto font-mono text-sm leading-relaxed">
        {text.split("\n").map((line) => (
          <div key={line}>
            <span className="text-muted select-none">$ </span>
            {line}
          </div>
        ))}
      </pre>
      <button
        onClick={copy}
        aria-label="Copy the command"
        className="absolute top-2.5 right-2.5 rounded-md border border-hl-med bg-overlay px-2.5 py-1 text-xs font-semibold text-subtle hover:text-text focus-visible:outline-2 focus-visible:outline-iris"
      >
        {copied ? "Copied" : "Copy"}
      </button>
    </div>
  );
}

function Shot({ src, alt, className = "", priority = false }: { src: string; alt: string; className?: string; priority?: boolean }) {
  return (
    <figure className={`overflow-hidden rounded-2xl shadow-window ring-1 ring-hl-med ${className}`}>
      <img src={src} alt={alt} width={1360} height={860} loading={priority ? "eager" : "lazy"} className="block h-auto w-full" />
    </figure>
  );
}

function Facts() {
  return (
    <section className="border-y border-hl-low bg-surface">
      <dl className="mx-auto grid max-w-6xl grid-cols-1 gap-x-16 px-6 py-16 lg:grid-cols-2">
        {FACTS.map(([label, text]) => (
          <div key={label} className="flex gap-6 border-b border-hl-low py-5 last:border-b-0 lg:nth-last-2:border-b-0">
            <dt className="w-16 shrink-0 pt-0.5 font-mono text-sm text-iris">{label}</dt>
            <dd className="leading-relaxed text-subtle">{text}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

function Themes() {
  return (
    <section className="mx-auto max-w-6xl px-6 py-24">
      <div>
        <div>
          <h2 className="text-3xl font-bold tracking-tight">Themes</h2>
          <p className="mt-4 max-w-xl text-lg leading-relaxed text-subtle text-pretty">
            The default, System, reads your GTK theme. A Rosé Pine, Catppuccin, Tokyo Night, Gruvbox, Nord or Dracula
            theme gets the matching palette, and any other theme gets dark or light. You can also pick one from the
            menu.
          </p>
        </div>
        <ul className="mt-10 grid grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-3">
          {THEMES.map((theme) => (
            <li key={theme.name} className="flex items-center gap-3 rounded-lg bg-surface px-3 py-2.5 ring-1 ring-hl-low">
              <span className="flex h-5 w-14 shrink-0 overflow-hidden rounded ring-1 ring-hl-med">
                {theme.colors.map((c, i) => (
                  <span key={c} className={i === 0 ? "flex-2" : "flex-1"} style={{ background: c }} />
                ))}
              </span>
              <span className="text-sm font-semibold">{theme.name}</span>
            </li>
          ))}
        </ul>
      </div>
      <Shot src={treeShot} alt="The tree view in Catppuccin Latte: processes grouped by app with their total CPU and memory, and a selected process with the Terminate and Kill buttons" className="mt-14" />
    </section>
  );
}

function Keys() {
  return (
    <section id="keys" className="border-y border-hl-low bg-surface">
      <div className="mx-auto grid max-w-6xl grid-cols-1 gap-12 px-6 py-20 lg:grid-cols-3">
        <div>
          <h2 className="text-3xl font-bold tracking-tight">Keys</h2>
          <p className="mt-4 leading-relaxed text-subtle">
            Every action has a key. On a Mac, Backspace works where these say Del.
          </p>
        </div>
        <dl className="grid grid-cols-1 gap-x-10 gap-y-4 sm:grid-cols-2 lg:col-span-2">
          {KEYS.map(([keys, what]) => (
            <div key={keys.join("+")} className="flex items-center gap-4">
              <dt className="flex w-28 shrink-0 gap-1.5">
                {keys.map((k) => (
                  <kbd
                    key={k}
                    className="inline-flex min-w-8 justify-center rounded-md border border-hl-med bg-overlay px-2 py-1 font-mono text-xs font-medium text-subtle"
                  >
                    {k}
                  </kbd>
                ))}
              </dt>
              <dd className="text-sm font-medium">{what}</dd>
            </div>
          ))}
        </dl>
      </div>
    </section>
  );
}

function Footer() {
  return (
    <footer className="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-4 px-6 py-8 text-sm text-muted">
      <span>Lookout · MIT license</span>
      <div className="flex gap-6 font-medium">
        <a href={REPO} className="hover:text-text">
          Source
        </a>
        <a href={`${REPO}/releases`} className="hover:text-text">
          Releases
        </a>
      </div>
    </footer>
  );
}

function GitHubIcon() {
  return (
    <svg viewBox="0 0 16 16" className="size-4" fill="currentColor" aria-hidden>
      <path d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0 0 16 8c0-4.42-3.58-8-8-8Z" />
    </svg>
  );
}
