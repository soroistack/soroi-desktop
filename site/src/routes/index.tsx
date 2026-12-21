import { createFileRoute } from "@tanstack/react-router";

import { Ai } from "~/features/landing/Ai";
import { AppsSection } from "~/features/landing/AppsSection";
import { Account } from "~/features/landing/Account";
import { Footer } from "~/features/landing/Footer";
import { Hero } from "~/features/landing/Hero";
import { InstallSection } from "~/features/landing/InstallSection";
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
    <>
      <Nav />
      <main className="mx-auto flex max-w-7xl flex-col gap-24 px-4 pb-10 sm:gap-32 sm:px-8">
        <Hero />
        <LatestChanges />
        <AppsSection />
        <InstallSection />
        <Setup />
        <Ai />
        <Platforms />
        <Account />
        <Themes />
        <Soroi />
        <Footer />
      </main>
    </>
  );
}
