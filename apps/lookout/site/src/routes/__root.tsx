/// <reference types="vite/client" />
import type { ReactNode } from "react";
import { HeadContent, Scripts, createRootRoute } from "@tanstack/react-router";

import processesShot from "~/assets/screenshots/processes.png";
import css from "~/styles.css?url";

const SITE = "https://lookout.kaarel.dev";
const TITLE = "Lookout: htop in a window, for Linux and macOS";
const DESCRIPTION =
  "A fast system monitor with Rosé Pine themes. See CPU, memory and load, and filter, sort and stop processes. Free and open source.";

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
      { property: "og:image", content: `${SITE}${processesShot}` },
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
