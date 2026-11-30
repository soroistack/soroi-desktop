import { useState } from "react";

export function Command({ text, compact = false }: { text: string; compact?: boolean }) {
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    await navigator.clipboard.writeText(text);
    setCopied(true);
    setTimeout(() => setCopied(false), 1600);
  };
  return (
    <div className={`relative rounded-xl bg-base pr-20 ring-1 ring-hl-low ${compact ? "px-3 py-2.5" : "px-4 py-3.5"}`}>
      <pre className={`overflow-x-auto font-mono leading-relaxed ${compact ? "text-xs" : "text-sm"}`}>
        {text.split("\n").map((line, i, lines) => (
          <div key={line}>
            {/* A line after a trailing backslash continues the command, so it gets no prompt. */}
            <span className="text-muted select-none">{lines[i - 1]?.endsWith("\\") ? "  " : "$ "}</span>
            {line}
          </div>
        ))}
      </pre>
      <button
        onClick={copy}
        aria-label="Copy the command"
        className="absolute top-2 right-2 rounded-md border border-hl-med bg-overlay px-2.5 py-1 text-xs font-semibold text-subtle transition-colors hover:text-text focus-visible:outline-2 focus-visible:outline-iris"
      >
        {copied ? "Copied" : "Copy"}
      </button>
    </div>
  );
}
