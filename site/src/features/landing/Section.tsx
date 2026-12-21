import type { ReactNode } from "react";

type Props = { id?: string; title: string; text?: ReactNode; children: ReactNode };

export function Section({ id, title, text, children }: Props) {
  return (
    <section id={id} className="grid scroll-mt-24 grid-cols-1 gap-8 lg:grid-cols-3 lg:gap-16">
      <div className="flex min-w-0 flex-col gap-3">
        <h2 className="font-display text-title font-medium tracking-tight">{title}</h2>
        {text && <div className="flex flex-col gap-3 text-pretty text-fg-muted">{text}</div>}
      </div>
      <div className="min-w-0 lg:col-span-2">{children}</div>
    </section>
  );
}
