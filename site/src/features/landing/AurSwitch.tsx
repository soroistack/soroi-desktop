import { AUR_HELPERS, setAurHelper, useAurHelper } from "./aur-helper";

export function AurSwitch() {
  const helper = useAurHelper();
  return (
    <div role="group" aria-label="AUR helper" className="flex shrink-0 rounded-lg bg-surface p-0.5">
      {AUR_HELPERS.map((name) => (
        <button
          key={name}
          aria-pressed={name === helper}
          onClick={() => setAurHelper(name)}
          className={`rounded-chip px-2 py-0.5 font-mono text-xs ${name === helper ? "bg-raised text-fg" : "text-fg-subtle hover:text-fg"}`}
        >
          {name}
        </button>
      ))}
    </div>
  );
}
