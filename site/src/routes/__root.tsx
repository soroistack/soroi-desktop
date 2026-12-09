/// <reference types="vite/client" />
import type { ReactNode } from "react";
import { HeadContent, Scripts, createRootRoute } from "@tanstack/react-router";

import lookoutShot from "~/assets/screenshots/lookout.png";
import { SITE } from "~/features/landing/links";
import { startTelemetry } from "~/features/telemetry/start";
import css from "~/styles.css?url";

startTelemetry();

const TITLE = "Soroi Desktop: small, fast apps for Linux and macOS";
const DESCRIPTION =
  "Desktop apps that do one job each: a calendar and a system monitor for Linux and macOS, and a status bar, notes, network, sound, display, device, disk, file, image, screenshot and lock screen apps for Linux. Free, open source, no account.";

export const Route = createRootRoute({
  head: () => ({
    meta: [
      { charSet: "utf-8" },
      { name: "viewport", content: "width=device-width, initial-scale=1" },
      { title: TITLE },
      { name: "description", content: DESCRIPTION },
      { name: "theme-color", content: "#191724", media: "(prefers-color-scheme: dark)" },
      { name: "theme-color", content: "#faf4ed", media: "(prefers-color-scheme: light)" },
      { property: "og:type", content: "website" },
      { property: "og:url", content: SITE },
      { property: "og:title", content: TITLE },
      { property: "og:description", content: DESCRIPTION },
      { property: "og:image", content: `${SITE}${lookoutShot}` },
      { name: "twitter:card", content: "summary_large_image" },
    ],
    links: [
      { rel: "stylesheet", href: css },
      { rel: "icon", type: "image/svg+xml", href: "/favicon.svg" },
      { rel: "apple-touch-icon", href: "/icon.png" },
    ],
  }),
  shellComponent: RootDocument,
});

function RootDocument({ children }: { children: ReactNode }) {
  return (
    <html lang="en">
      <head>
        <HeadContent />
      </head>
      <body>
        {children}
        <Scripts />
      </body>
    </html>
  );
}
