import soroiLogo from "~/assets/soroi.svg";
import { buttonClasses } from "./button-classes";
import { GitHubIcon } from "./GitHubIcon";
import { REPO, SOROI } from "./links";

const LINKS: [string, string][] = [
  ["/#apps", "Apps"],
  ["/#setup", "Setup"],
  ["/#ai", "AI"],
  ["/#platforms", "Platforms"],
  ["/#account", "Account"],
  [SOROI, "Web apps"],
];

export function Nav() {
  return (
    <header className="sticky top-0 z-10 border-b border-line bg-canvas/80 backdrop-blur-xl">
      <div className="mx-auto flex h-16 max-w-7xl items-center gap-3 px-4 sm:px-8">
        <a href={SOROI} aria-label="Soroi home page" className="shrink-0 rounded-control">
          <img src={soroiLogo} alt="" className="size-7 rounded-md" />
        </a>
        <span aria-hidden className="text-line-strong">
          /
        </span>
        <a href="/" className="flex min-w-0 items-center gap-2.5 rounded-control">
          <img src="/favicon.svg" alt="" className="size-6 rounded-md" />
          <span className="truncate font-display text-base font-medium tracking-tight">Soroi Desktop</span>
        </a>
        <nav className="ml-5 hidden gap-6 text-sm text-fg-muted lg:flex">
          {LINKS.map(([href, label]) => (
            <a key={href} href={href} className="hover:text-fg">
              {label}
            </a>
          ))}
        </nav>
        <div className="ml-auto flex shrink-0 items-center gap-2">
          <a href={REPO} className={`${buttonClasses("secondary")} max-sm:hidden`}>
            <GitHubIcon />
            Source
          </a>
          <a href="#install" className={buttonClasses("primary")}>
            Install
          </a>
        </div>
      </div>
    </header>
  );
}
