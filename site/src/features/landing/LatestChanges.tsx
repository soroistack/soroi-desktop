import { APPS } from "./apps";
import changelog from "./changelog.json";

type Release = { version: string; date: string; changes: { kind: string; text: string }[] };

const SHOWN_DAYS = 20;

const releases = APPS.flatMap((app) =>
  ((changelog as Record<string, Release[]>)[app.dir ?? app.id] ?? [])
    .filter((release) => release.changes.length > 0)
    .map((release) => ({ app, ...release })),
);
const DAYS = [...new Set(releases.map((release) => release.date))]
  .sort((a, b) => b.localeCompare(a))
  .slice(0, SHOWN_DAYS)
  .map((date) => ({ date, releases: releases.filter((release) => release.date === date) }));

const formatDate = (date: string) =>
  new Date(`${date}T00:00:00Z`).toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" });

export function LatestChanges() {
  return (
    <section id="changes" className="scroll-mt-8">
      <div className="mx-auto grid max-w-6xl grid-cols-1 gap-8 px-4 pb-20 sm:px-6 lg:grid-cols-12 lg:gap-16">
        <div className="lg:col-span-4">
          <h2 className="text-3xl font-bold tracking-tight">Latest changes</h2>
          <p className="mt-4 leading-relaxed text-pretty text-subtle">
            Every app release, newest first. Scroll for more, or open an app for its full history.
          </p>
        </div>
        <ol className="max-h-96 min-w-0 overflow-y-auto overscroll-contain rounded-2xl bg-surface px-5 lg:col-span-8">
          {DAYS.map((day) => (
            <li key={day.date}>
              <time dateTime={day.date} className="sticky top-0 block bg-surface pt-4 pb-2 text-sm font-medium text-muted">
                {formatDate(day.date)}
              </time>
              <ul className="flex flex-col gap-4 pb-4">
                {day.releases.map((release) => (
                  <li key={`${release.app.id}-${release.version}`} className="grid grid-cols-1 gap-2 sm:grid-cols-[10rem_1fr] sm:gap-6">
                    <a
                      href={`/${release.app.id}#changes`}
                      className="flex items-center gap-2 self-start font-medium transition-colors hover:text-iris"
                    >
                      <img src={release.app.icon} alt="" className="size-5" />
                      {release.app.name}
                      <span className="font-mono text-xs text-muted">{release.version}</span>
                    </a>
                    <ul className="flex flex-col gap-1.5 leading-relaxed text-subtle">
                      {release.changes.map((change) => (
                        <li key={change.text} className="flex gap-3">
                          <span className="w-8 shrink-0 pt-0.5 font-mono text-xs text-muted uppercase">
                            {change.kind === "fix" ? "Fix" : "New"}
                          </span>
                          <span>{change.text}</span>
                        </li>
                      ))}
                    </ul>
                  </li>
                ))}
              </ul>
            </li>
          ))}
        </ol>
      </div>
    </section>
  );
}
