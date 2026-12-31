import { type DesktopApp, sharedLanding } from "./apps";

const firstSentence = (text: string) => text.split(". ")[0]?.replace(/\.?$/, ".");

export function AppCard({ app }: { app: DesktopApp }) {
  return (
    <article
      id={app.id}
      className="group relative flex scroll-mt-24 flex-col gap-5 overflow-hidden rounded-panel bg-surface px-5 pt-5 shadow-highlight transition-colors hover:bg-raised"
    >
      <div className="flex items-center gap-3">
        <img src={app.icon} alt="" className="size-10 shrink-0" />
        <div className="min-w-0 flex-1">
          <h4 className="font-medium">
            <a href={sharedLanding(app) ?? `/${app.id}`} className="after:absolute after:inset-0">
              {app.name}
            </a>
          </h4>
          <p className="text-sm text-fg-subtle">{app.job}</p>
        </div>
        <span aria-hidden className="text-sm text-fg-muted transition-colors group-hover:text-fg">
          Open →
        </span>
      </div>
      <p className="flex-1 text-sm leading-6 text-pretty text-fg-muted">{firstSentence(app.summary)}</p>
      {app.shot ? (
        <img
          src={app.shot.src}
          alt=""
          width={app.shot.width}
          height={app.shot.height}
          loading="lazy"
          className="h-44 w-full rounded-t-lg object-cover object-top"
        />
      ) : (
        <div className="grid h-44 place-items-center rounded-t-lg bg-canvas">
          <img src={app.icon} alt="" className="size-16" />
        </div>
      )}
    </article>
  );
}
