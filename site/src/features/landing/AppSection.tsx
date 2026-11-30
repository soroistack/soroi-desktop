import type { DesktopApp } from "./apps";
import { Command } from "./Command";
import { Shot } from "./Shot";

export function AppSection({ app, flip }: { app: DesktopApp; flip: boolean }) {
  const tall = app.shot.height > app.shot.width;
  return (
    <section id={app.id} className="scroll-mt-8 border-t border-hl-low">
      <div className="mx-auto grid max-w-6xl grid-cols-1 items-center gap-12 px-4 py-20 sm:px-6 lg:grid-cols-12 lg:gap-16">
        <div className={`lg:col-span-5 ${flip ? "lg:order-2" : ""}`}>
          <div className="flex items-center gap-4">
            <img src={app.icon} alt="" className="size-12" />
            <div>
              <h2 className="text-3xl font-bold tracking-tight">{app.name}</h2>
              <p className="font-mono text-sm text-muted">{app.job}</p>
            </div>
          </div>
          <p className="mt-6 max-w-xl text-lg leading-relaxed text-pretty text-subtle">{app.summary}</p>
          <dl className="mt-8 divide-y divide-hl-low border-y border-hl-low">
            {app.facts.map(([label, text]) => (
              <div key={label} className="flex gap-5 py-4">
                <dt className="w-24 shrink-0 pt-0.5 font-mono text-sm text-iris">{label}</dt>
                <dd className="leading-relaxed text-subtle">{text}</dd>
              </div>
            ))}
          </dl>
          <p className="mt-6 text-sm font-medium text-muted">{app.systems}</p>
          <div className="mt-3">
            <Command text={`yay -S soroi-${app.id}-bin`} compact />
          </div>
        </div>
        <div className={`lg:col-span-7 ${flip ? "lg:order-1" : ""} ${tall ? "mx-auto w-full max-w-xs" : ""}`}>
          <Shot {...app.shot} />
        </div>
      </div>
    </section>
  );
}
