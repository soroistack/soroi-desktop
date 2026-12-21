import { type KeyboardEvent, useEffect, useRef, useState } from "react";

import { APPS, GROUPS } from "./apps";

const LISTED = GROUPS.flatMap((group) => APPS.filter((app) => app.group === group.id));

export function AppFinder() {
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);

  useEffect(() => {
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (event.key.toLowerCase() !== "k" || (!event.metaKey && !event.ctrlKey)) return;
      event.preventDefault();
      input.current?.scrollIntoView({ block: "center" });
      input.current?.focus({ preventScroll: true });
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const needle = query.trim().toLowerCase();
  const matches = LISTED.filter((app) => `${app.name} ${app.job}`.toLowerCase().includes(needle));

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (matches.length === 0) return;
      const step = event.key === "ArrowDown" ? 1 : -1;
      const next = (active + step + matches.length) % matches.length;
      setActive(next);
      list.current?.children[next]?.scrollIntoView({ block: "nearest", behavior: "instant" });
    } else if (event.key === "Enter") {
      const app = matches[active];
      if (app) window.location.assign(`/${app.id}`);
    } else if (event.key === "Escape") {
      setQuery("");
      setActive(0);
      input.current?.blur();
    }
  };

  return (
    <div className="flex min-w-0 flex-col overflow-hidden rounded-panel bg-surface shadow-menu">
      <label className="flex items-center gap-3 border-b border-line px-4 py-3">
        <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeLinecap="round" className="size-4 shrink-0 text-fg-subtle" aria-hidden>
          <circle cx="7" cy="7" r="4.75" />
          <path d="m10.5 10.5 3.25 3.25" />
        </svg>
        <input
          ref={input}
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
            setActive(0);
          }}
          onKeyDown={onKeyDown}
          role="combobox"
          aria-expanded="true"
          aria-controls="app-list"
          aria-activedescendant={matches[active] && `find-${matches[active].id}`}
          aria-label="Find an app"
          placeholder="Find an app"
          className="min-w-0 flex-1 bg-transparent outline-none placeholder:text-fg-subtle"
        />
        <span aria-hidden className="flex gap-1">
          {["⌘", "K"].map((key) => (
            <kbd
              key={key}
              className="inline-flex h-5 min-w-5 items-center justify-center rounded-chip bg-raised px-1.5 font-mono text-xs text-fg-muted shadow-kbd"
            >
              {key}
            </kbd>
          ))}
        </span>
      </label>
      <div ref={list} id="app-list" role="listbox" aria-label="Apps" className="flex h-96 flex-col gap-0.5 overflow-y-auto p-2">
        {matches.map((app, index) => (
          <a
            key={app.id}
            id={`find-${app.id}`}
            role="option"
            aria-selected={index === active}
            href={`/${app.id}`}
            onMouseMove={() => setActive(index)}
            className={`flex shrink-0 items-center gap-3 rounded-control px-2.5 py-2 ${index === active ? "bg-raised" : ""}`}
          >
            <img src={app.icon} alt="" className="size-7 shrink-0" />
            <span className="min-w-0 flex-1 truncate">
              <span className="font-medium">{app.name}</span>
              <span className="ml-2 text-sm text-fg-subtle">{app.job}</span>
            </span>
            {index === active && <span className="text-sm text-fg-muted">Open →</span>}
          </a>
        ))}
        {matches.length === 0 && <p className="px-2.5 py-6 text-center text-sm text-fg-subtle">No app called “{query}”.</p>}
      </div>
    </div>
  );
}
