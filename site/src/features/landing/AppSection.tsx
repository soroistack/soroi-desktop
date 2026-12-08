import { type DesktopApp, appDir, appHasBrew, appVersion } from "./apps";
import { useAurHelper } from "./aur-helper";
import { AppFacts } from "./AppFacts";
import { AppJob } from "./AppJob";
import { AppWeb } from "./AppWeb";
import { Command } from "./Command";
import { Shot } from "./Shot";

export function AppSection({ app, flip }: { app: DesktopApp; flip: boolean }) {
  const helper = useAurHelper();
  const tall = app.shot ? app.shot.height > app.shot.width : false;
  return (
    <section id={app.id} className="scroll-mt-8 border-t border-hl-low">
      <div
        className={`mx-auto grid max-w-6xl grid-cols-1 items-center gap-12 px-4 py-20 sm:px-6 lg:gap-16 ${app.shot ? "lg:grid-cols-12" : ""}`}
      >
        <div className={app.shot ? `lg:col-span-5 ${flip ? "lg:order-2" : ""}` : "max-w-2xl"}>
          <div className="flex items-center gap-4">
            <img src={app.icon} alt="" className="size-12" />
            <div>
              <h3 className="text-3xl font-bold tracking-tight">
                <a
                  href={`/${app.id}`}
                  className="rounded decoration-hl-high underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-iris"
                >
                  {app.name}
                </a>
              </h3>
              <AppJob app={app} />
            </div>
          </div>
          <p className="mt-6 max-w-xl text-lg leading-relaxed text-pretty text-subtle">{app.summary}</p>
          <AppFacts facts={app.facts} />
          <p className="mt-6 text-sm font-medium text-muted">{app.systems}</p>
          <div className="mt-3 flex flex-col gap-2">
            <Command text={(!appVersion(app) && app.install) || `${helper} -S soroi-${app.id}-bin`} compact />
            {appHasBrew(app) && <Command text={`brew install ${appDir(app)}`} compact />}
          </div>
          <AppWeb app={app} />
        </div>
        {app.shot && (
          <div className={`lg:col-span-7 ${flip ? "lg:order-1" : ""} ${tall ? "mx-auto w-full max-w-xs" : ""}`}>
            <Shot {...app.shot} />
          </div>
        )}
      </div>
    </section>
  );
}
