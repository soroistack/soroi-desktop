import type { DesktopApp } from "./apps";
import changelog from "./changelog.json";
import { Section } from "./Section";

type Release = { version: string; date: string; changes: { kind: string; text: string }[] };

const RELEASES = changelog as Record<string, Release[]>;
const SHOWN = 4;

const formatDate = (date: string) =>
  new Date(`${date}T00:00:00Z`).toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" });

export function AppChanges({ app }: { app: DesktopApp }) {
  const releases = RELEASES[app.dir ?? app.id] ?? [];
  if (releases.length === 0) return null;
  const older = releases.slice(SHOWN);
  return (
    <Section id="changes" title="Changes" text={<p>What each release of {app.name} added and fixed, newest first.</p>}>
      <ReleaseList releases={releases.slice(0, SHOWN)} />
      {older.length > 0 && (
        <details className="group mt-4">
          <summary className="cursor-pointer list-none font-medium text-fg-muted hover:text-fg">
            <span className="group-open:hidden">Show {older.length} older releases</span>
            <span className="hidden group-open:inline">Hide older releases</span>
          </summary>
          <div className="mt-4">
            <ReleaseList releases={older} />
          </div>
        </details>
      )}
    </Section>
  );
}

function ReleaseList({ releases }: { releases: Release[] }) {
  return (
    <ol className="divide-y divide-line border-y border-line">
      {releases.map((release) => (
        <li key={release.version} className="grid grid-cols-1 gap-2 py-4 sm:grid-cols-4 sm:gap-6">
          <div>
            <h3 className="font-mono text-sm">{release.version}</h3>
            <time dateTime={release.date} className="text-sm text-fg-subtle">
              {formatDate(release.date)}
            </time>
          </div>
          {release.changes.length > 0 ? (
            <ul className="flex flex-col gap-1.5 text-fg-muted sm:col-span-3">
              {release.changes.map((change) => (
                <li key={change.text} className="flex gap-3">
                  <span className="w-8 shrink-0 pt-0.5 font-mono text-xs text-fg-subtle uppercase">
                    {change.kind === "fix" ? "Fix" : "New"}
                  </span>
                  <span>{change.text}</span>
                </li>
              ))}
            </ul>
          ) : (
            <p className="text-fg-subtle sm:col-span-3">Build and packaging changes only.</p>
          )}
        </li>
      ))}
    </ol>
  );
}
