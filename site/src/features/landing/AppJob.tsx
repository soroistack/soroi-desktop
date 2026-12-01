import { type DesktopApp, appDir, appVersion } from "./apps";
import { REPO } from "./links";

export function AppJob({ app }: { app: DesktopApp }) {
  const version = appVersion(app);
  return (
    <p className="font-mono text-sm text-muted">
      {app.job}
      {version && (
        <>
          {" · "}
          <a
            href={`${REPO}/releases/tag/${appDir(app)}-v${version}`}
            className="rounded hover:text-text focus-visible:outline-2 focus-visible:outline-iris"
          >
            {version}
          </a>
        </>
      )}
    </p>
  );
}
