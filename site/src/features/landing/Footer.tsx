import { AUTH, REPO, SOROI } from "./links";

export function Footer() {
  return (
    <footer className="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-4 border-t border-hl-low px-4 py-8 text-sm text-muted sm:px-6">
      <span>Soroi Desktop · MIT license</span>
      <div className="flex gap-6 font-medium">
        <a href={REPO} className="rounded hover:text-text focus-visible:outline-2 focus-visible:outline-iris">
          Source
        </a>
        <a href={`${REPO}/releases`} className="rounded hover:text-text focus-visible:outline-2 focus-visible:outline-iris">
          Releases
        </a>
        <a href={AUTH} className="rounded hover:text-text focus-visible:outline-2 focus-visible:outline-iris">
          Soroi Auth
        </a>
        <a href={SOROI} className="rounded hover:text-text focus-visible:outline-2 focus-visible:outline-iris">
          Soroi
        </a>
      </div>
    </footer>
  );
}
