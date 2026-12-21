export function FactList({ facts }: { facts: [string, string][] }) {
  return (
    <dl className="divide-y divide-line border-y border-line">
      {facts.map(([label, text]) => (
        <div key={label} className="grid gap-1 py-4 sm:grid-cols-4 sm:gap-6">
          <dt className="font-medium">{label}</dt>
          <dd className="text-fg-muted sm:col-span-3">{text}</dd>
        </div>
      ))}
    </dl>
  );
}
