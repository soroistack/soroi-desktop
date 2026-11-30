import { APPS } from "./apps";

export function AppIndex() {
  return (
    <ol aria-label="The apps" className="divide-y divide-hl-low rounded-2xl bg-surface p-2 ring-1 ring-hl-med">
      {APPS.map((app, i) => (
        <li key={app.id} className="rise" style={{ animationDelay: `${120 + i * 60}ms` }}>
          <a
            href={`#${app.id}`}
            className="group flex items-center gap-4 rounded-lg px-3 py-3 transition-colors hover:bg-hl-low focus-visible:outline-2 focus-visible:outline-iris"
          >
            <img src={app.icon} alt="" className="size-9 shrink-0" />
            <span className="min-w-0 flex-1">
              <span className="block font-semibold">{app.name}</span>
              <span className="block truncate text-sm text-subtle">{app.job}</span>
            </span>
            <span aria-hidden className="font-mono text-sm text-muted transition-transform group-hover:translate-x-1">
              →
            </span>
          </a>
        </li>
      ))}
    </ol>
  );
}
