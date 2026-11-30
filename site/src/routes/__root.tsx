/// <reference types="vite/client" />
import type { ReactNode } from "react";
import { HeadContent, Scripts, createRootRoute } from "@tanstack/react-router";

import lookoutShot from "~/assets/screenshots/lookout.png";
import css from "~/styles.css?url";

const SITE = "https://desktop.soroi.dev";
const TITLE = "Soroi Desktop: small, fast apps for Linux";
const DESCRIPTION =
  "A system monitor, a network manager, a volume control, a calendar popover, an Arch update manager and a launcher. Free, open source, no account.";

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
      { rel: "canonical", href: SITE },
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
