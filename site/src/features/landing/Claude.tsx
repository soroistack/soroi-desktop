import { MCP_VERSION } from "./apps";
import { useAurHelper } from "./aur-helper";
import { AurSwitch } from "./AurSwitch";
import { Command } from "./Command";
import { SITE } from "./links";

const ASKS: [string, string][] = [
  ["Burrow", "Find the tax PDF in my Downloads."],
  ["Headroom", "What uses my disk space, and what could we clear?"],
  ["Upkeep", "Update my Soroi apps."],
  ["Matinee", "Find the scene in this movie where they reach the island."],
  ["Dispatch", "Add a task: fix the login page in ~/Code/site."],
  ["Lookout", "Why is my computer slow right now?"],
  ["Earshot", "Play the sound through my headphones."],
  ["Notes", "Write down what we found in a new note."],
];

export function Claude() {
  const helper = useAurHelper();
  return (
    <section id="claude" className="scroll-mt-8 border-t border-hl-low">
      <div className="mx-auto grid max-w-6xl grid-cols-1 gap-12 px-4 py-20 sm:px-6 lg:grid-cols-12 lg:gap-16">
        <div className="min-w-0 lg:col-span-5">
          <h2 className="text-3xl font-bold tracking-tight">Ask Claude to use your apps</h2>
          <p className="mt-4 max-w-xl text-lg leading-relaxed text-pretty text-subtle">
            soroi-mcp gives Claude Code and Claude Desktop the apps you have installed. Claude finds, reads and
            opens things for you. Claude Code asks before it uses a tool, and updates still wait for you in Upkeep.
          </p>
          <div className="mt-8">
            <Command text={`${helper} -S soroi-mcp-bin\nclaude mcp add --scope user soroi-desktop -- soroi-mcp`} />
          </div>
          <div className="mt-3 flex items-start justify-between gap-4">
            <p className="font-mono text-xs text-muted">soroi-mcp {MCP_VERSION} · video tools need ffmpeg</p>
            <AurSwitch />
          </div>
          <h3 className="mt-8 mb-2 font-mono text-sm text-iris">Debian and Ubuntu</h3>
          <Command text={`curl -fsSL ${SITE}/install.sh | sh -s -- --deb soroi-mcp`} />
          <h3 className="mt-6 mb-2 font-mono text-sm text-iris">macOS</h3>
          <Command text="brew install soroistack/soroi-desktop/soroi-mcp" />
        </div>
        <dl className="divide-y divide-hl-low border-y border-hl-low lg:col-span-7">
          {ASKS.map(([app, ask]) => (
            <div key={app} className="flex gap-5 py-5">
              <dt className="w-24 shrink-0 pt-0.5 font-mono text-sm text-iris">{app}</dt>
              <dd className="leading-relaxed text-subtle">{ask}</dd>
            </div>
          ))}
        </dl>
      </div>
    </section>
  );
}
