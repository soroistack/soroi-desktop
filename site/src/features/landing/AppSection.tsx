import { type DesktopApp, appDir, appVersion } from "./apps";
import { Command } from "./Command";
import { REPO } from "./links";
import { Shot } from "./Shot";

export function AppSection({ app, flip }: { app: DesktopApp; flip: boolean }) {
  const version = appVersion(app);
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
              <h3 className="text-3xl font-bold tracking-tight">{app.name}</h3>
              <p className="font-mono text-sm text-muted">
                {app.job}
                {version && (
                  <>
                    {" · "}
                    <a
                      href={`${REPO}/releases/tag/${appDir(app)}-v${version}`}
                      className="rounded hover:text-text focus-visible:outline-2 focus-visible:outline-iris"
                    >
                      {version}
                    </a>
                  </>
                )}
              </p>
            </div>
          </div>
          <p className="mt-6 max-w-xl text-lg leading-relaxed text-pretty text-subtle">{app.summary}</p>
          <dl className="mt-8 divide-y divide-hl-low border-y border-hl-low">
            {app.facts.map(([label, text]) => (
              <div key={label} className="flex gap-5 py-4">
                <dt className="w-28 shrink-0 pt-0.5 font-mono text-sm text-iris">{label}</dt>
                <dd className="leading-relaxed text-subtle">{text}</dd>
              </div>
            ))}
          </dl>
          <p className="mt-6 text-sm font-medium text-muted">{app.systems}</p>
          <div className="mt-3 flex flex-col gap-2">
            <Command text={app.install ?? `yay -S soroi-${app.id}-bin`} compact />
            {app.group === "both" && <Command text={`brew install ${app.id}`} compact />}
          </div>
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
