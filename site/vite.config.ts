import { readFileSync } from "node:fs";

import tailwindcss from "@tailwindcss/vite";
import { tanstackStart } from "@tanstack/react-start/plugin/vite";
import viteReact from "@vitejs/plugin-react";
import { defineConfig } from "vite";
import tsConfigPaths from "vite-tsconfig-paths";

export default defineConfig({
  server: { port: 3121, strictPort: true },
  // The prerender step fetches pages from a preview server. In the Docker build "localhost"
  // resolves to ::1 while the fetch goes to 127.0.0.1, so the server must listen there.
  preview: { host: "127.0.0.1" },
  plugins: [
    tsConfigPaths({ projects: ["./tsconfig.json"] }),
    // Every page is rendered to static HTML at build time. The server only serves files.
    tanstackStart({
      prerender: { enabled: true, crawlLinks: true, failOnError: true, filter: ({ path }) => !path.includes("#") },
      pages: [{ path: "/sitemap.xml" }],
    }),
    // install.sh reads the released versions from /versions.json.
    {
      name: "versions-json",
      applyToEnvironment: (environment) => environment.name === "client",
      generateBundle() {
        const source = readFileSync("src/features/landing/versions.json", "utf8");
        this.emitFile({ type: "asset", fileName: "versions.json", source });
      },
    },
    viteReact(),
    tailwindcss(),
  ],
});
