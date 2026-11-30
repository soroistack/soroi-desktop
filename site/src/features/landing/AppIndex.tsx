import { APPS, GROUPS } from "./apps";

export function AppIndex() {
  let row = 0;
  return (
    <nav aria-label="The apps" className="rounded-2xl bg-surface p-2 ring-1 ring-hl-med">
      {GROUPS.map((group) => (
        <div key={group.id} className="py-1">
          <p className="flex items-baseline justify-between px-3 pt-2 pb-1 text-xs font-semibold text-subtle">
            <span>{group.title}</span>
            <span className="font-mono font-normal text-muted">{group.platforms}</span>
          </p>
          <ul>
            {APPS.filter((app) => app.group === group.id).map((app) => (
              <li key={app.id} className="rise" style={{ animationDelay: `${100 + row++ * 35}ms` }}>
                <a
                  href={`#${app.id}`}
                  className="group flex items-center gap-3 rounded-lg px-3 py-1.5 transition-colors hover:bg-hl-low focus-visible:outline-2 focus-visible:outline-iris"
                >
                  <img src={app.icon} alt="" className="size-7 shrink-0" />
                  <span className="min-w-0 flex-1 truncate text-sm">
                    <span className="font-semibold">{app.name}</span>
                    <span className="text-subtle"> · {app.job}</span>
                  </span>
                  <span aria-hidden className="font-mono text-sm text-muted transition-transform group-hover:translate-x-1">
                    →
                  </span>
                </a>
              </li>
            ))}
          </ul>
        </div>
      ))}
    </nav>
  );
}
