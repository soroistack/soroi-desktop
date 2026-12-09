import { type DesktopApp, APPS } from "./apps";
import { AppChanges } from "./AppChanges";
import { AppConfig } from "./AppConfig";
import { AppFacts } from "./AppFacts";
import { AppInstall } from "./AppInstall";
import { AppJob } from "./AppJob";
import { AppWeb } from "./AppWeb";
import { MORE_SHOTS } from "./more-shots";
import { Shot } from "./Shot";

const isTall = (shot: { width: number; height: number }) => shot.height > shot.width;

export function AppPage({ app }: { app: DesktopApp }) {
  const at = APPS.indexOf(app);
  const before = APPS[at - 1];
  const after = APPS[at + 1];
  const more = MORE_SHOTS[app.id] ?? [];
  return (
    <main>
      <section className="mx-auto max-w-6xl px-4 pt-10 pb-20 sm:px-6 sm:pt-16">
        <div className={`grid grid-cols-1 items-center gap-12 lg:gap-16 ${app.shot ? "lg:grid-cols-12" : ""}`}>
          <div className={app.shot ? "min-w-0 lg:col-span-5" : "max-w-2xl"}>
            <div className="flex items-center gap-4">
              <img src={app.icon} alt="" className="size-14" />
              <div>
                <h1 className="text-4xl font-bold tracking-tight sm:text-5xl">{app.name}</h1>
                <AppJob app={app} />
              </div>
            </div>
            <p className="mt-6 max-w-xl text-lg leading-relaxed text-pretty text-subtle">{app.summary}</p>
            <AppFacts facts={app.facts} />
            <p className="mt-6 text-sm font-medium text-muted">{app.systems}</p>
            <AppWeb app={app} />
          </div>
          {app.shot && (
            <div className={`min-w-0 lg:col-span-7 ${isTall(app.shot) ? "mx-auto w-full max-w-xs" : ""}`}>
              <Shot {...app.shot} />
            </div>
          )}
        </div>
        {more.length > 0 && (
          <div className="mt-16 grid grid-cols-1 items-center gap-8 md:grid-cols-2">
            {more.map((shot) => (
              <div key={shot.src} className={isTall(shot) ? "mx-auto w-full max-w-xs" : ""}>
                <Shot {...shot} />
              </div>
            ))}
          </div>
        )}
      </section>
      <AppInstall app={app} />
      <AppConfig app={app} />
      <AppChanges app={app} />
      <nav aria-label="Other apps" className="mx-auto grid max-w-6xl grid-cols-2 gap-4 px-4 py-10 sm:px-6">
        {before ? (
          <a href={`/${before.id}`} className="rounded-lg focus-visible:outline-2 focus-visible:outline-iris">
            <span className="block text-sm text-muted">Previous app</span>
            <span className="font-semibold hover:text-iris">{before.name}</span>
          </a>
        ) : (
          <span />
        )}
        {after && (
          <a href={`/${after.id}`} className="rounded-lg text-right focus-visible:outline-2 focus-visible:outline-iris">
            <span className="block text-sm text-muted">Next app</span>
            <span className="font-semibold hover:text-iris">{after.name}</span>
          </a>
        )}
      </nav>
    </main>
  );
}
