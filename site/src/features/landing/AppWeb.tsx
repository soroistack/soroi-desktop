import type { DesktopApp } from "./apps";

export function AppWeb({ app }: { app: DesktopApp }) {
  if (!app.web) return null;
  const host = `${app.web}.soroi.dev`;
  return (
    <p className="mt-3 text-sm text-muted">
      In the browser:{" "}
      <a
        href={`https://${host}`}
        className="rounded font-medium text-text underline decoration-hl-high underline-offset-4 hover:text-iris focus-visible:outline-2 focus-visible:outline-iris"
      >
        {host}
      </a>
    </p>
  );
}
