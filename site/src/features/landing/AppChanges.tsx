import type { DesktopApp } from "./apps";
import changelog from "./changelog.json";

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
    <section id="changes" className="scroll-mt-8">
      <div className="mx-auto grid max-w-6xl grid-cols-1 gap-10 px-4 py-16 sm:px-6 lg:grid-cols-12 lg:gap-16">
        <div className="lg:col-span-4">
          <h2 className="text-3xl font-bold tracking-tight">Changes</h2>
          <p className="mt-4 leading-relaxed text-pretty text-subtle">
            What each release of {app.name} added and fixed, newest first.
          </p>
        </div>
        <div className="min-w-0 lg:col-span-8">
          <ReleaseList releases={releases.slice(0, SHOWN)} />
          {older.length > 0 && (
            <details className="group mt-6">
              <summary className="cursor-pointer list-none rounded-lg font-medium text-iris hover:text-text focus-visible:outline-2 focus-visible:outline-iris">
                <span className="group-open:hidden">Show {older.length} older releases</span>
                <span className="hidden group-open:inline">Hide older releases</span>
              </summary>
              <div className="mt-6">
                <ReleaseList releases={older} />
              </div>
            </details>
          )}
        </div>
      </div>
    </section>
  );
}

function ReleaseList({ releases }: { releases: Release[] }) {
  return (
    <ol className="divide-y divide-hl-low border-y border-hl-low">
      {releases.map((release) => (
        <li key={release.version} className="grid grid-cols-1 gap-3 py-5 sm:grid-cols-[8rem_1fr] sm:gap-6">
          <div>
            <h3 className="font-mono text-sm text-iris">{release.version}</h3>
            <time dateTime={release.date} className="text-sm text-muted">
              {formatDate(release.date)}
            </time>
          </div>
          {release.changes.length > 0 ? (
            <ul className="flex flex-col gap-2 leading-relaxed text-subtle">
              {release.changes.map((change) => (
                <li key={change.text} className="flex gap-3">
                  <span className="w-8 shrink-0 pt-0.5 font-mono text-xs text-muted uppercase">
                    {change.kind === "fix" ? "Fix" : "New"}
                  </span>
                  <span>{change.text}</span>
                </li>
              ))}
            </ul>
          ) : (
            <p className="leading-relaxed text-muted">Build and packaging changes only.</p>
          )}
        </li>
      ))}
    </ol>
  );
}
