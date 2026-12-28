import { createFileRoute, notFound } from "@tanstack/react-router";

import { AppPage } from "~/features/landing/AppPage";
import { APPS, runsOnMac } from "~/features/landing/apps";
import { Footer } from "~/features/landing/Footer";
import { SITE } from "~/features/landing/links";
import { Nav } from "~/features/landing/Nav";
import { Soroi } from "~/features/landing/Soroi";

const findApp = (id: string) => APPS.find((app) => app.id === id);

export const Route = createFileRoute("/$app")({
  loader: ({ params }) => {
    if (!findApp(params.app)) throw notFound();
  },
  head: ({ params }) => {
    const app = findApp(params.app);
    if (!app) return {};
    const title = `${app.name}: ${app.job.replace(/\b[A-Z](?=[a-z ])/g, (letter) => letter.toLowerCase())} for ${runsOnMac(app) ? "Linux and macOS" : "Linux"}`;
    const url = `${SITE}/${app.id}`;
    return {
      meta: [
        { title },
        { name: "description", content: app.summary },
        { property: "og:url", content: url },
        { property: "og:title", content: title },
        { property: "og:description", content: app.summary },
        { property: "og:image", content: `${SITE}${app.shot?.src ?? "/icon.png"}` },
        { name: "twitter:card", content: app.shot ? "summary_large_image" : "summary" },
      ],
      links: [{ rel: "canonical", href: url }],
    };
  },
  component: Page,
});

function Page() {
  const app = findApp(Route.useParams().app);
  if (!app) return null;
  return (
    <>
      <Nav />
      <main className="mx-auto flex max-w-7xl flex-col gap-24 px-4 pb-10 sm:gap-32 sm:px-8">
        <AppPage app={app} />
        <Soroi />
        <Footer />
      </main>
    </>
  );
}
