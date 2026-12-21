import { MCP_VERSION } from "./apps";
import { useAurHelper } from "./aur-helper";
import { AurSwitch } from "./AurSwitch";
import { Command } from "./Command";
import { FactList } from "./FactList";
import { SITE } from "./links";
import { Section } from "./Section";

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

export function Ai() {
  const helper = useAurHelper();
  return (
    <Section
      id="ai"
      title="Ask your AI to use your apps"
      text={
        <p>
          soroi-mcp is an MCP server, so any AI app that speaks MCP can use the apps you have installed: Claude, Codex,
          Cursor, Gemini CLI and others. It finds, reads and opens things for you. Most AI apps ask before they use a
          tool, and updates still wait for you in Upkeep.
        </p>
      }
    >
      <div className="flex flex-col gap-6">
        <FactList facts={ASKS} />
        <div>
          <div className="flex items-center justify-between gap-4 pb-2">
            <h3 className="font-medium">Arch Linux</h3>
            <AurSwitch />
          </div>
          <Command text={`${helper} -S soroi-mcp-bin`} />
        </div>
        <div>
          <h3 className="pb-2 font-medium">Debian and Ubuntu</h3>
          <Command text={`curl -fsSL ${SITE}/install.sh | sh -s -- --deb soroi-mcp`} />
        </div>
        <div>
          <h3 className="pb-2 font-medium">macOS</h3>
          <Command text="brew install soroistack/soroi-desktop/soroi-mcp" />
        </div>
        <div>
          <h3 className="pb-2 font-medium">Add it to your AI app</h3>
          <Command text={"claude mcp add --scope user soroi-desktop -- soroi-mcp\ncodex mcp add soroi-desktop -- soroi-mcp"} />
        </div>
        <p className="text-sm text-fg-subtle">
          Version {MCP_VERSION}. Other apps: add a stdio server with the command soroi-mcp. The video tools need ffmpeg.
        </p>
      </div>
    </Section>
  );
}
