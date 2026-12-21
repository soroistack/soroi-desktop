import { APPS } from "./apps";
import changelog from "./changelog.json";
import { Section } from "./Section";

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
    <Section
      id="changes"
      title="Latest changes"
      text={<p>Every app release, newest first. Scroll for more, or open an app for its full history.</p>}
    >
      <ol className="max-h-96 overflow-y-auto overscroll-contain rounded-panel bg-surface px-5">
        {DAYS.map((day) => (
          <li key={day.date}>
            <time dateTime={day.date} className="sticky top-0 block bg-surface pt-4 pb-2 font-medium">
              {formatDate(day.date)}
            </time>
            <ul className="flex flex-col gap-2.5 pb-4">
              {day.releases.map((release) => (
                <li key={`${release.app.id}-${release.version}`} className="grid grid-cols-1 gap-1 sm:grid-cols-[10rem_1fr] sm:gap-3">
                  <a href={`/${release.app.id}#changes`} className="flex items-center gap-1.5 self-start text-fg hover:text-fg-muted">
                    <img src={release.app.icon} alt="" className="size-4 rounded-sm" />
                    {release.app.name}
                    <span className="font-mono text-xs text-fg-subtle">{release.version}</span>
                  </a>
                  <ul className="flex flex-col gap-1.5 text-fg-muted">
                    {release.changes.map((change) => (
                      <li key={change.text} className="flex gap-3">
                        <span className="w-8 shrink-0 pt-0.5 font-mono text-xs text-fg-subtle uppercase">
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
    </Section>
  );
}
