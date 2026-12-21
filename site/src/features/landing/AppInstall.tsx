import type { DesktopApp } from "./apps";
import { useAurHelper } from "./aur-helper";
import { AurSwitch } from "./AurSwitch";
import { Command } from "./Command";
import { installMethods } from "./install";
import { Section } from "./Section";

export function AppInstall({ app }: { app: DesktopApp }) {
  const methods = installMethods(new Set([app.id]), useAurHelper()).filter((method) => method.command);
  return (
    <Section
      id="install"
      title={`Install ${app.name}`}
      text={
        <p>
          Free, MIT license. To install more apps at once,{" "}
          <a href="/#pick" className="text-fg underline underline-offset-4">
            pick them on the home page
          </a>
          .
        </p>
      }
    >
      <div className="flex flex-col gap-6">
        {methods.map((method) => (
          <div key={method.id} className="min-w-0">
            <div className="flex items-center justify-between gap-4 pb-2">
              <h3 className="font-medium">{method.label}</h3>
              {method.id === "arch" && <AurSwitch />}
            </div>
            <Command text={method.command ?? ""} />
            {(method.id === "linux" || method.id === "debian") && <p className="pt-2 text-sm text-fg-subtle">{method.note}</p>}
          </div>
        ))}
        <p className="text-sm text-fg-subtle">The source build needs Rust 1.88 or newer.</p>
      </div>
    </Section>
  );
}
