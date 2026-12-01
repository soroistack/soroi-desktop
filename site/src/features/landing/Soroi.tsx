import { SOROI } from "./links";

export function Soroi() {
  return (
    <section id="soroi" className="scroll-mt-8 border-t border-hl-low">
      <div className="mx-auto flex max-w-6xl flex-col items-start gap-6 px-4 py-16 sm:px-6 lg:flex-row lg:items-center lg:justify-between lg:gap-16">
        <div className="max-w-2xl">
          <h2 className="text-3xl font-bold tracking-tight">All your dev tools, in one place</h2>
          <p className="mt-4 text-lg leading-relaxed text-pretty text-subtle">
            Soroi Desktop is the part of Soroi that runs on your computer. The other part runs in the browser: notes,
            issues and more for your team, with the same people and workspaces in every app.
          </p>
        </div>
        <a
          href={SOROI}
          className="shrink-0 rounded-lg border border-hl-med bg-overlay px-4 py-2.5 text-sm font-semibold hover:bg-hl-med focus-visible:outline-2 focus-visible:outline-iris"
        >
          See soroi.dev
        </a>
      </div>
    </section>
  );
}
