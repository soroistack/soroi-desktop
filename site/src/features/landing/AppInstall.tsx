import type { DesktopApp } from "./apps";
import { useAurHelper } from "./aur-helper";
import { AurSwitch } from "./AurSwitch";
import { Command } from "./Command";
import { installMethods } from "./install";

export function AppInstall({ app }: { app: DesktopApp }) {
  const methods = installMethods(new Set([app.id]), useAurHelper()).filter((method) => method.command);
  return (
    <section id="install" className="scroll-mt-8 border-y border-hl-low bg-surface">
      <div className="mx-auto grid max-w-6xl grid-cols-1 gap-10 px-4 py-16 sm:px-6 lg:grid-cols-12 lg:gap-16">
        <div className="lg:col-span-4">
          <h2 className="text-3xl font-bold tracking-tight">Install {app.name}</h2>
          <p className="mt-4 leading-relaxed text-pretty text-subtle">
            Free, MIT license. To install more apps at once,{" "}
            <a href="/#pick" className="font-semibold text-text underline decoration-hl-high underline-offset-4 hover:decoration-iris">
              pick them on the home page
            </a>
            .
          </p>
        </div>
        <div className="flex min-w-0 flex-col gap-6 lg:col-span-8">
          {methods.map((method) => (
            <div key={method.id} className="min-w-0">
              <div className="mb-2 flex items-center justify-between gap-4">
                <h3 className="font-mono text-sm text-iris">{method.label}</h3>
                {method.id === "arch" && <AurSwitch />}
              </div>
              <Command text={method.command ?? ""} />
              {(method.id === "linux" || method.id === "debian") && <p className="mt-2 text-xs leading-relaxed text-muted">{method.note}</p>}
            </div>
          ))}
          <p className="text-sm text-muted">The source build needs Rust 1.88 or newer.</p>
        </div>
      </div>
    </section>
  );
}
