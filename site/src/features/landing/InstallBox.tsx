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
    <div className="min-w-0">
      <div role="tablist" aria-label="Install with" className="-mx-1 flex flex-wrap gap-1 pb-3">
        {methods.map((method) => (
          <button
            key={method.id}
            role="tab"
            aria-selected={method.id === active}
            onClick={() => setActive(method.id)}
            className={`rounded-control px-3 py-1.5 text-sm font-medium ${
              method.id === active ? "bg-raised text-fg" : "text-fg-muted hover:text-fg"
            }`}
          >
            {method.label}
          </button>
        ))}
      </div>
      {current?.command ? (
        <Command text={current.command} />
      ) : (
        <p className="rounded-control bg-surface px-4 py-3.5 text-sm text-fg-muted">Tick an app to get its command.</p>
      )}
      <div className="flex items-start justify-between gap-4 pt-3">
        <p className="text-sm text-fg-subtle">{current?.note}</p>
        {(active === "arch" || active === "setup") && <AurSwitch />}
      </div>
    </div>
  );
}
