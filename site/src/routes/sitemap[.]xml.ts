import { createFileRoute } from "@tanstack/react-router";

import { APPS } from "~/features/landing/apps";
import { SITE } from "~/features/landing/links";

// Rendered to a file at build time, like the pages.
export const Route = createFileRoute("/sitemap.xml")({
  server: {
    handlers: {
      GET: () => {
        const urls = ["/", ...APPS.map((app) => `/${app.id}`)].map((path) => `  <url><loc>${SITE}${path}</loc></url>`);
        return new Response(
          `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${urls.join("\n")}\n</urlset>\n`,
          { headers: { "Content-Type": "application/xml" } },
        );
      },
    },
  },
});
