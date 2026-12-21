import { THEMES } from "./links";
import { Section } from "./Section";

export function Themes() {
  return (
    <Section
      title="Themes"
      text={
        <p>
          Every app shares one set of palettes. The default, System, reads your GTK theme: a Rosé Pine, Catppuccin, Tokyo
          Night, Gruvbox, Nord or Dracula theme gets the matching palette, and any other theme gets dark or light. On
          macOS it follows light and dark mode.
        </p>
      }
    >
      <ul className="grid grid-cols-1 gap-2 sm:grid-cols-2">
        {THEMES.map((theme) => (
          <li key={theme.name} className="flex items-center gap-3 rounded-control bg-surface px-3 py-2.5">
            <span className="flex h-5 w-14 shrink-0 overflow-hidden rounded ring-1 ring-line">
              {theme.colors.map((c, i) => (
                <span key={c} className={i === 0 ? "flex-2" : "flex-1"} style={{ background: c }} />
              ))}
            </span>
            <span className="text-sm font-medium">{theme.name}</span>
          </li>
        ))}
      </ul>
    </Section>
  );
}
