import { useState } from "react";

import { Command } from "./Command";
import { INSTALL } from "./links";

export function InstallBox() {
  const [active, setActive] = useState<(typeof INSTALL)[number]["id"]>("arch");
  const current = INSTALL.find((i) => i.id === active) ?? INSTALL[0];
  return (
    <div id="install" className="min-w-0 scroll-mt-8 rounded-2xl bg-surface p-2 shadow-window ring-1 ring-hl-med">
      <div role="tablist" aria-label="Install with" className="flex gap-1 p-1">
        {INSTALL.map((i) => (
          <button
            key={i.id}
            role="tab"
            aria-selected={i.id === active}
            onClick={() => setActive(i.id)}
            className={`rounded-lg px-3 py-1.5 text-sm font-semibold transition-colors focus-visible:outline-2 focus-visible:outline-iris ${
              i.id === active ? "bg-iris/15 text-iris" : "text-subtle hover:text-text"
            }`}
          >
            {i.label}
          </button>
        ))}
      </div>
      <div className="mt-1">
        <Command text={current.command} />
      </div>
      <p className="px-3 pt-2 pb-2 text-xs leading-relaxed font-medium text-muted">{current.note}</p>
    </div>
  );
}
