import { useState } from "react";

export function Command({ text }: { text: string }) {
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    await navigator.clipboard.writeText(text);
    setCopied(true);
    setTimeout(() => setCopied(false), 1600);
  };
  return (
    <div className="relative rounded-control bg-surface py-3.5 pr-20 pl-4 shadow-highlight">
      <pre className="overflow-x-auto font-mono text-sm leading-relaxed">
        {text.split("\n").map((line, i, lines) => (
          <div key={i}>
            <span className="text-fg-subtle select-none">{lines[i - 1]?.endsWith("\\") ? "  " : "$ "}</span>
            {line}
          </div>
        ))}
      </pre>
      <button
        onClick={copy}
        aria-label="Copy the command"
        className="absolute top-2.5 right-2.5 rounded-chip bg-raised px-2.5 py-1 text-xs font-medium text-fg-muted hover:text-fg"
      >
        {copied ? "Copied" : "Copy"}
      </button>
    </div>
  );
}
