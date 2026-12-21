import { buttonClasses } from "./button-classes";
import { SOROI } from "./links";

export function Soroi() {
  return (
    <section
      id="soroi"
      className="flex scroll-mt-24 flex-col items-start gap-6 rounded-panel bg-surface p-6 shadow-highlight sm:p-8 lg:flex-row lg:items-center lg:justify-between"
    >
      <div className="flex max-w-2xl flex-col gap-3">
        <h2 className="font-display text-title font-medium tracking-tight">All your apps, one login</h2>
        <p className="text-pretty text-fg-muted">
          Soroi Desktop is the part of Soroi that runs on your computer. The other part runs in the browser: notes,
          issues and more for your team, with the same people and workspaces in every app.
        </p>
      </div>
      <a href={SOROI} className={buttonClasses("primary", "lg")}>
        See soroi.dev
      </a>
    </section>
  );
}
