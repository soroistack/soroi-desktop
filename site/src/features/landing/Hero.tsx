import { useState } from "react";

import { AppIndex } from "./AppIndex";
import { APPS } from "./apps";
import { InstallBox } from "./InstallBox";

export function Hero() {
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set(["dayglass", "lookout"]));
  return (
    <section className="mx-auto max-w-6xl px-4 pt-10 pb-20 sm:px-6 sm:pt-16">
      <div className="grid grid-cols-1 gap-12 lg:grid-cols-12 lg:gap-16">
        <div className="lg:col-span-7">
          <h1 className="max-w-2xl text-5xl leading-tight font-bold tracking-tight text-balance sm:text-6xl">
            Small desktop apps that stay out of your way.
          </h1>
          <p className="mt-6 max-w-xl text-lg leading-relaxed text-pretty text-subtle">
            {APPS.length} apps for Linux and macOS, from a calendar and a system monitor to a lock screen. Each one does
            one job, opens at once and follows your system theme. The calendar, notes and the system monitor run on both systems.
          </p>
          <p className="mt-6 font-mono text-xs text-muted">Arch, Debian, Ubuntu and macOS · Free · MIT license · Rust · No account</p>
          <div className="mt-10 max-w-xl lg:sticky lg:top-8">
            <InstallBox picked={picked} />
          </div>
        </div>
        <div className="lg:col-span-5 lg:pt-2">
          <AppIndex picked={picked} onChange={setPicked} />
        </div>
      </div>
    </section>
  );
}
