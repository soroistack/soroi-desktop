import { THEMES } from "./links";

export function Themes() {
  return (
    <section className="mx-auto max-w-6xl px-4 py-24 sm:px-6">
      <h2 className="text-3xl font-bold tracking-tight">Themes</h2>
      <p className="mt-4 max-w-xl text-lg leading-relaxed text-pretty text-subtle">
        All six apps share one set of palettes. The default, System, reads your GTK theme: a Rosé Pine, Catppuccin,
        Tokyo Night, Gruvbox, Nord or Dracula theme gets the matching palette, and any other theme gets dark or light.
        On macOS it follows light and dark mode.
      </p>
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
    </section>
  );
}
