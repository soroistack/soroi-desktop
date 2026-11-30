import type { GROUPS } from "./apps";

export function GroupHeading({ group, count }: { group: (typeof GROUPS)[number]; count: number }) {
  return (
    <div id={`group-${group.id}`} className="scroll-mt-8 border-t border-hl-med bg-surface">
      <div className="mx-auto flex max-w-6xl flex-col gap-2 px-4 py-10 sm:px-6 lg:flex-row lg:items-baseline lg:gap-10">
        <div className="shrink-0">
          <h2 className="text-2xl font-bold tracking-tight">
            {group.title} <span className="font-medium text-muted">{count}</span>
          </h2>
          <p className="font-mono text-sm text-muted">{group.platforms}</p>
        </div>
        <p className="max-w-2xl leading-relaxed text-pretty text-subtle">{group.note}</p>
      </div>
    </div>
  );
}
