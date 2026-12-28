import { AppCard } from "./AppCard";
import { APPS, GROUPS } from "./apps";

export function AppsSection() {
  return (
    <section id="apps" className="flex scroll-mt-24 flex-col gap-12">
      <div className="flex max-w-2xl flex-col gap-3">
        <h2 className="font-display text-title font-medium tracking-tight">The apps</h2>
        <p className="text-fg-muted">
          Open an app to see its screenshots, settings and install commands. They run on Linux and macOS. Rove is for Arch Linux only.
        </p>
      </div>
      {GROUPS.map((group) => (
        <div key={group.id} id={`group-${group.id}`} className="flex scroll-mt-24 flex-col gap-6">
          <div className="flex max-w-3xl flex-col gap-1">
            <h3 className="text-lg font-medium">{group.title}</h3>
            <p className="text-pretty text-fg-muted">{group.note}</p>
          </div>
          <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3">
            {APPS.filter((app) => app.group === group.id).map((app) => (
              <AppCard key={app.id} app={app} />
            ))}
          </div>
        </div>
      ))}
    </section>
  );
}
