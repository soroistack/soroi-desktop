import { GitHubIcon } from "./GitHubIcon";
import { REPO, SOROI } from "./links";

export function Nav() {
  return (
    <header className="mx-auto flex max-w-6xl items-center justify-between px-4 py-6 sm:px-6">
      <a href="/" className="flex items-center gap-3 rounded-lg focus-visible:outline-2 focus-visible:outline-iris">
        <img src="/favicon.svg" alt="" className="size-8" />
        <span className="text-lg font-bold tracking-tight whitespace-nowrap">
          Soroi <span className="font-medium text-subtle">Desktop</span>
        </span>
      </a>
      <nav className="flex items-center gap-1 text-sm font-semibold text-subtle">
        <a
          href="/#apps"
          className="hidden rounded-lg px-3 py-2 hover:bg-hl-low hover:text-text focus-visible:outline-2 focus-visible:outline-iris md:block"
        >
          Apps
        </a>
        <a
          href="/#setup"
          className="hidden rounded-lg px-3 py-2 hover:bg-hl-low hover:text-text focus-visible:outline-2 focus-visible:outline-iris md:block"
        >
          Setup
        </a>
        <a
          href="/#claude"
          className="hidden rounded-lg px-3 py-2 hover:bg-hl-low hover:text-text focus-visible:outline-2 focus-visible:outline-iris md:block"
        >
          Claude
        </a>
        <a
          href="/#platforms"
          className="hidden rounded-lg px-3 py-2 hover:bg-hl-low hover:text-text focus-visible:outline-2 focus-visible:outline-iris md:block"
        >
          Platforms
        </a>
        <a
          href="/#account"
          className="hidden rounded-lg px-3 py-2 hover:bg-hl-low hover:text-text focus-visible:outline-2 focus-visible:outline-iris md:block"
        >
          Account
        </a>
        <a
          href={SOROI}
          className="rounded-lg px-3 py-2 whitespace-nowrap hover:bg-hl-low hover:text-text focus-visible:outline-2 focus-visible:outline-iris"
        >
          soroi.dev
        </a>
        <a
          href={REPO}
          className="ml-1 flex items-center gap-2 rounded-lg border border-hl-med bg-overlay px-3 py-2 text-text hover:bg-hl-med focus-visible:outline-2 focus-visible:outline-iris"
        >
          <GitHubIcon />
          <span className="sr-only sm:not-sr-only">Source</span>
        </a>
      </nav>
    </header>
  );
}
