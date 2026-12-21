import { AppFinder } from "./AppFinder";
import { APPS } from "./apps";
import { buttonClasses } from "./button-classes";

export function Hero() {
  return (
    <section className="grid grid-cols-1 items-center gap-12 pt-8 sm:pt-16 lg:grid-cols-[1fr_minmax(0,28rem)] lg:gap-16">
      <div className="flex max-w-2xl flex-col gap-6">
        <h1 className="font-display text-4xl leading-tight font-medium tracking-tight sm:text-6xl">
          Small desktop apps that stay out of your way
        </h1>
        <p className="text-lg leading-8 text-pretty text-fg-muted">
          {APPS.length} apps for Linux and macOS, from a calendar and a system monitor to a lock screen. Each one does
          one job, opens at once and follows your system theme.
        </p>
        <div className="flex flex-wrap gap-3">
          <a href="#install" className={buttonClasses("primary", "lg")}>
            Install
          </a>
          <a href="#apps" className={buttonClasses("secondary", "lg")}>
            See the apps
          </a>
        </div>
        <p className="font-mono text-sm text-fg-subtle">Arch, Debian, Ubuntu and macOS. Free, no account.</p>
      </div>
      <AppFinder />
    </section>
  );
}
