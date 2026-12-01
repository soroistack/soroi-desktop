import { useState } from "react";

import { useAurHelper } from "./aur-helper";
import { AurSwitch } from "./AurSwitch";
import { Command } from "./Command";
import { installMethods } from "./install";

export function InstallBox({ picked }: { picked: ReadonlySet<string> }) {
  const [active, setActive] = useState("arch");
  const methods = installMethods(picked, useAurHelper());
  const current = methods.find((method) => method.id === active);
  return (
    <div id="install" className="min-w-0 scroll-mt-8 rounded-2xl bg-surface p-2 shadow-window ring-1 ring-hl-med">
      <div role="tablist" aria-label="Install with" className="flex flex-wrap gap-1 p-1">
        {methods.map((method) => (
          <button
            key={method.id}
            role="tab"
            aria-selected={method.id === active}
            onClick={() => setActive(method.id)}
            className={`rounded-lg px-3 py-1.5 text-sm font-semibold transition-colors focus-visible:outline-2 focus-visible:outline-iris ${
              method.id === active ? "bg-iris/15 text-iris" : "text-subtle hover:text-text"
            }`}
          >
            {method.label}
          </button>
        ))}
      </div>
      <div className="mt-1">
        {current?.command ? (
          <Command text={current.command} />
        ) : (
          <p className="rounded-xl bg-base px-4 py-3.5 text-sm text-subtle ring-1 ring-hl-low">
            Pick an app in the list to get its command.
          </p>
        )}
      </div>
      <div className="flex items-start justify-between gap-4 px-3 pt-2 pb-2">
        <p className="text-xs leading-relaxed font-medium text-muted">{current?.note}</p>
        {(active === "arch" || active === "setup") && <AurSwitch />}
      </div>
    </div>
  );
}
