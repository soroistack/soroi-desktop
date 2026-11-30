import { AppIndex } from "./AppIndex";
import { InstallBox } from "./InstallBox";

export function Hero() {
  return (
    <section className="mx-auto max-w-6xl px-4 pt-10 pb-20 sm:px-6 sm:pt-16">
      <div className="grid grid-cols-1 gap-12 lg:grid-cols-12 lg:gap-16">
        <div className="lg:col-span-7">
          <h1 className="max-w-2xl text-5xl leading-tight font-bold tracking-tight text-balance sm:text-6xl">
            Small Linux apps that stay out of your way.
          </h1>
          <p className="mt-6 max-w-xl text-lg leading-relaxed text-pretty text-subtle">
            Six desktop apps for Linux, two of them for macOS too, for the jobs a tray icon or a terminal does
            badly: processes, networks, sound, your calendar, system updates and launching things. Each one does
            one job, opens at once and follows your system theme.
          </p>
          <p className="mt-6 font-mono text-xs text-muted">Free · MIT license · Rust · No account</p>
          <div className="mt-10 max-w-xl">
            <InstallBox />
          </div>
        </div>
        <div className="lg:col-span-5 lg:pt-2">
          <AppIndex />
        </div>
      </div>
    </section>
  );
}
