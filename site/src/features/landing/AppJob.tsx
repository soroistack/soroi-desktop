import { type DesktopApp, appDir, appVersion } from "./apps";
import { REPO } from "./links";

export function AppJob({ app }: { app: DesktopApp }) {
  const version = appVersion(app);
  return (
    <p className="text-lg text-fg-subtle">
      {app.job}
      {version && (
        <>
          {" "}
          <a
            href={`${REPO}/releases/tag/${appDir(app)}-v${version}`}
            className="font-mono text-sm hover:text-fg"
          >
            {version}
          </a>
        </>
      )}
    </p>
  );
}
