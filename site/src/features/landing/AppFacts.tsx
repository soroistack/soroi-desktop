import type { DesktopApp } from "./apps";

export function AppFacts({ facts }: { facts: DesktopApp["facts"] }) {
  return (
    <dl className="mt-8 divide-y divide-hl-low border-y border-hl-low">
      {facts.map(([label, text]) => (
        <div key={label} className="flex gap-5 py-4">
          <dt className="w-28 shrink-0 pt-0.5 font-mono text-sm text-iris">{label}</dt>
          <dd className="leading-relaxed text-subtle">{text}</dd>
        </div>
      ))}
    </dl>
  );
}
