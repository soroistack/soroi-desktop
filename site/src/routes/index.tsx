import { createFileRoute } from "@tanstack/react-router";

import { AppSection } from "~/features/landing/AppSection";
import { Ai } from "~/features/landing/Ai";
import { APPS, GROUPS } from "~/features/landing/apps";
import { Account } from "~/features/landing/Account";
import { Footer } from "~/features/landing/Footer";
import { GroupHeading } from "~/features/landing/GroupHeading";
import { Hero } from "~/features/landing/Hero";
import { LatestChanges } from "~/features/landing/LatestChanges";
import { Nav } from "~/features/landing/Nav";
import { Platforms } from "~/features/landing/Platforms";
import { Setup } from "~/features/landing/Setup";
import { Soroi } from "~/features/landing/Soroi";
import { SITE } from "~/features/landing/links";
import { Themes } from "~/features/landing/Themes";

export const Route = createFileRoute("/")({
  head: () => ({ links: [{ rel: "canonical", href: `${SITE}/` }] }),
  component: Home,
});

function Home() {
  return (
    <div className="min-h-dvh bg-base font-sans">
      <Nav />
      <main>
        <Hero />
        <LatestChanges />
        <Setup />
        <Ai />
        <Platforms />
        <div id="apps" className="scroll-mt-8">
          {GROUPS.map((group) => {
            const apps = APPS.filter((app) => app.group === group.id);
            return (
              <div key={group.id}>
                <GroupHeading group={group} count={apps.length} />
                {apps.map((app, i) => (
                  <AppSection key={app.id} app={app} flip={i % 2 === 1} />
                ))}
              </div>
            );
          })}
        </div>
        <Account />
        <Themes />
        <Soroi />
      </main>
      <Footer />
    </div>
  );
}
