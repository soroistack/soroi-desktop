import { type DesktopApp, APPS } from "./apps";
import { AppChanges } from "./AppChanges";
import { AppConfig } from "./AppConfig";
import { AppInstall } from "./AppInstall";
import { AppJob } from "./AppJob";
import { buttonClasses } from "./button-classes";
import { FactList } from "./FactList";
import { MORE_SHOTS } from "./more-shots";
import { NibSpeed } from "./NibSpeed";
import { RoveTest } from "./RoveTest";
import { Section } from "./Section";
import { Shot } from "./Shot";

const isTall = (shot: { width: number; height: number }) => shot.height > shot.width;

export function AppPage({ app }: { app: DesktopApp }) {
  const at = APPS.indexOf(app);
  const before = APPS[at - 1];
  const after = APPS[at + 1];
  const more = MORE_SHOTS[app.id] ?? [];
  const tall = app.shot && isTall(app.shot);
  return (
    <>
      <section
        className={`grid grid-cols-1 gap-10 pt-10 sm:gap-14 sm:pt-20 ${tall ? "items-center lg:grid-cols-[1fr_minmax(0,24rem)]" : ""}`}
      >
        <div className="flex max-w-3xl flex-col items-start gap-6">
          <div className="flex items-center gap-5">
            <img src={app.icon} alt="" className="size-14 shrink-0 sm:size-20" />
            <div>
              <h1 className="font-display text-4xl leading-tight font-medium tracking-tight sm:text-6xl">{app.name}</h1>
              <AppJob app={app} />
            </div>
          </div>
          <p className="max-w-2xl text-lg leading-8 text-pretty text-fg-muted">{app.summary}</p>
          <div className="flex flex-wrap gap-3">
            <a href="#install" className={buttonClasses("primary", "lg")}>
              Install
            </a>
            {app.web && (
              <a href={`https://${app.web}.soroi.dev`} className={buttonClasses("secondary", "lg")}>
                Open {app.web}.soroi.dev
              </a>
            )}
          </div>
          <p className="font-mono text-sm text-fg-subtle">{app.systems}</p>
        </div>
        {app.shot && <Shot {...app.shot} />}
      </section>
      <Section title="What you get">
        <FactList facts={app.facts} />
      </Section>
      {app.id === "rove" && <RoveTest />}
      {app.id === "nib" && <NibSpeed />}
      {more.length > 0 && (
        <section aria-label="Screenshots" className={`grid grid-cols-1 items-center gap-8 ${more.length > 1 ? "md:grid-cols-2" : ""}`}>
          {more.map((shot) => (
            <div key={shot.src} className={isTall(shot) ? "mx-auto w-full max-w-xs" : ""}>
              <Shot {...shot} />
            </div>
          ))}
        </section>
      )}
      <AppInstall app={app} />
      <AppConfig app={app} />
      <AppChanges app={app} />
      <nav aria-label="Other apps" className="grid grid-cols-3 items-end gap-4">
        {before ? (
          <a href={`/${before.id}`} className="group">
            <span className="block text-sm text-fg-subtle">Previous app</span>
            <span className="font-medium transition-colors group-hover:text-fg-muted">{before.name}</span>
          </a>
        ) : (
          <span />
        )}
        <a href="/#apps" className="text-center font-medium hover:text-fg-muted">
          All apps
        </a>
        {after && (
          <a href={`/${after.id}`} className="group text-right">
            <span className="block text-sm text-fg-subtle">Next app</span>
            <span className="font-medium transition-colors group-hover:text-fg-muted">{after.name}</span>
          </a>
        )}
      </nav>
    </>
  );
}
