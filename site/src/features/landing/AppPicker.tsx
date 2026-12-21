import { APPS, appVersion, GROUPS } from "./apps";

type Props = { picked: ReadonlySet<string>; onChange: (picked: ReadonlySet<string>) => void };

export function AppPicker({ picked, onChange }: Props) {
  const toggle = (id: string) => {
    const next = new Set(picked);
    if (!next.delete(id)) next.add(id);
    onChange(next);
  };
  return (
    <div id="pick" role="group" aria-label="Apps to install" className="scroll-mt-24">
      <div className="flex items-center gap-4 pb-4 text-sm">
        <span className="text-fg-muted">
          {picked.size} of {APPS.length} picked
        </span>
        <button onClick={() => onChange(new Set(APPS.map((app) => app.id)))} className="font-medium text-fg-muted hover:text-fg">
          All
        </button>
        <button onClick={() => onChange(new Set())} className="font-medium text-fg-muted hover:text-fg">
          None
        </button>
      </div>
      <div className="grid grid-cols-1 gap-6 sm:grid-cols-3">
        {GROUPS.map((group) => (
          <div key={group.id}>
            <h3 className="pb-1 text-sm text-fg-subtle">{group.title}</h3>
            <ul>
              {APPS.filter((app) => app.group === group.id).map((app) => (
                <li key={app.id}>
                  <label className="-mx-2 flex cursor-pointer items-center gap-2.5 rounded-control px-2 py-1.5 transition-colors hover:bg-raised">
                    <input
                      type="checkbox"
                      checked={picked.has(app.id)}
                      onChange={() => toggle(app.id)}
                      className="size-4 shrink-0 accent-ink"
                    />
                    <img src={app.icon} alt="" className="size-6 shrink-0" />
                    <span className="min-w-0 flex-1 truncate text-sm font-medium">{app.name}</span>
                    <span className="font-mono text-xs text-fg-subtle">{appVersion(app) ?? "source"}</span>
                  </label>
                </li>
              ))}
            </ul>
          </div>
        ))}
      </div>
    </div>
  );
}
