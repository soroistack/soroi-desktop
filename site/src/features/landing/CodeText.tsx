export function CodeText({ text }: { text: string }) {
  return text.split("`").map((part, i) =>
    i % 2 === 1 ? (
      <code key={i} className={`font-mono text-text [font-variant-ligatures:none] ${part.length > 24 ? "break-words" : "whitespace-nowrap"}`}>
        {part}
      </code>
    ) : (
      part
    ),
  );
}
