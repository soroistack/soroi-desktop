import { APPS, appVersion, GROUPS } from "./apps";

type Props = { picked: ReadonlySet<string>; onChange: (picked: ReadonlySet<string>) => void };

export function AppIndex({ picked, onChange }: Props) {
  let row = 0;
  const toggle = (id: string) => {
    const next = new Set(picked);
    if (!next.delete(id)) next.add(id);
    onChange(next);
  };
  return (
    <section aria-labelledby="pick" className="rounded-2xl bg-surface p-2 ring-1 ring-hl-med">
      <div className="flex items-center justify-between gap-3 px-3 pt-2 pb-1">
        <h2 id="pick" className="text-sm font-bold">
          Pick your apps
        </h2>
        <div className="flex gap-1 text-xs font-semibold text-subtle">
          <button
            onClick={() => onChange(new Set(APPS.map((app) => app.id)))}
            className="rounded-md px-2 py-1 hover:bg-hl-low hover:text-text focus-visible:outline-2 focus-visible:outline-iris"
          >
            All
          </button>
          <button
            onClick={() => onChange(new Set())}
            className="rounded-md px-2 py-1 hover:bg-hl-low hover:text-text focus-visible:outline-2 focus-visible:outline-iris"
          >
            None
          </button>
        </div>
      </div>
      {GROUPS.map((group) => (
        <div key={group.id} className="py-1">
          <p className="flex items-baseline justify-between px-3 pt-2 pb-1 text-xs font-semibold text-subtle">
            <span>{group.title}</span>
            <span className="font-mono font-normal text-muted">{group.platforms}</span>
          </p>
          <ul>
            {APPS.filter((app) => app.group === group.id).map((app) => (
              <li
                key={app.id}
                className="rise flex items-center rounded-lg transition-colors hover:bg-hl-low"
                style={{ animationDelay: `${100 + row++ * 35}ms` }}
              >
                <label className="flex min-w-0 flex-1 cursor-pointer items-center gap-3 py-1.5 pl-3">
                  <input
                    type="checkbox"
                    checked={picked.has(app.id)}
                    onChange={() => toggle(app.id)}
                    className="size-4 shrink-0 accent-iris"
                  />
                  <img src={app.icon} alt="" className="size-7 shrink-0" />
                  <span className="min-w-0 flex-1 truncate text-sm">
                    <span className="font-semibold">{app.name}</span>
                    <span className="text-subtle"> · {app.job}</span>
                  </span>
                  <span className="font-mono text-xs text-muted">{appVersion(app) ?? "source"}</span>
                </label>
                <a
                  href={`/${app.id}`}
                  aria-label={`About ${app.name}`}
                  className="group rounded-lg px-3 py-2 focus-visible:outline-2 focus-visible:outline-iris"
                >
                  <span aria-hidden className="block font-mono text-sm text-muted transition-transform group-hover:translate-x-1">
                    →
                  </span>
                </a>
              </li>
            ))}
          </ul>
        </div>
      ))}
      <a
        href="#install"
        className="m-1 block rounded-lg bg-iris/15 px-3 py-2 text-center text-sm font-semibold text-iris focus-visible:outline-2 focus-visible:outline-iris lg:hidden"
      >
        {picked.size === 0 ? "Pick an app above" : `Get the command for ${picked.size} ${picked.size === 1 ? "app" : "apps"}`}
      </a>
    </section>
  );
}
