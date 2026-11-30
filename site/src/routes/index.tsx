import { createFileRoute } from "@tanstack/react-router";

import { AppSection } from "~/features/landing/AppSection";
import { APPS } from "~/features/landing/apps";
import { Account } from "~/features/landing/Account";
import { Footer } from "~/features/landing/Footer";
import { Hero } from "~/features/landing/Hero";
import { Nav } from "~/features/landing/Nav";
import { Themes } from "~/features/landing/Themes";

export const Route = createFileRoute("/")({ component: Home });

function Home() {
  return (
    <div className="min-h-dvh bg-base font-sans">
      <Nav />
      <main>
        <Hero />
        <div id="apps" className="scroll-mt-8">
          {APPS.map((app, i) => (
            <AppSection key={app.id} app={app} flip={i % 2 === 1} />
          ))}
        </div>
        <Account />
        <Themes />
      </main>
      <Footer />
    </div>
  );
}
