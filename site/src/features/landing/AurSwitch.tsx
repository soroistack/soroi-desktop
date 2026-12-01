import { AUR_HELPERS, setAurHelper, useAurHelper } from "./aur-helper";

export function AurSwitch() {
  const helper = useAurHelper();
  return (
    <div role="group" aria-label="AUR helper" className="flex shrink-0 rounded-lg bg-base p-0.5 ring-1 ring-hl-low">
      {AUR_HELPERS.map((name) => (
        <button
          key={name}
          aria-pressed={name === helper}
          onClick={() => setAurHelper(name)}
          className={`rounded-md px-2 py-0.5 font-mono text-xs transition-colors focus-visible:outline-2 focus-visible:outline-iris ${
            name === helper ? "bg-overlay text-text" : "text-muted hover:text-text"
          }`}
        >
          {name}
        </button>
      ))}
    </div>
  );
}
