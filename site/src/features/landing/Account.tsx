import { SOROI } from "./links";

const POINTS: [string, string][] = [
  ["Local", "Settings and caches stay in your home folder. Nothing about how you use the apps is collected."],
  ["Network", "An app goes online only for its job: a calendar feed, the Arch news, a question for Claude. And for crash reports."],
  [
    "Crashes",
    "When an app crashes, it sends a crash report to the Soroi team on its next start: the error, where in the code it happened, the app version and your system. No files and nothing you typed. Turn it off with Send crash reports in the app, or with crash_reports=false in its settings file.",
  ],
  ["Bugs", "Report a bug in the app sends a note you write, with your e-mail if you add it. Only when you press Send."],
  ["Sync", "Notes and Dayglass save on your computer first. Both sync with your Soroi workspace once you connect it in Settings."],
];

export function Account() {
  return (
    <section id="account" className="scroll-mt-8 border-y border-hl-low bg-surface">
      <div className="mx-auto grid max-w-6xl grid-cols-1 gap-12 px-4 py-20 sm:px-6 lg:grid-cols-12 lg:gap-16">
        <div className="lg:col-span-5">
          <h2 className="text-3xl font-bold tracking-tight">No account</h2>
          <p className="mt-4 max-w-xl text-lg leading-relaxed text-pretty text-subtle">
            Every app works on its own, with nothing to sign up for. The apps that hold your data will also sync with{" "}
            <a href={SOROI} className="font-semibold text-text underline decoration-hl-high underline-offset-4 hover:decoration-iris">
              Soroi
            </a>
            , if you want them to.
          </p>
        </div>
        <dl className="divide-y divide-hl-med border-y border-hl-med lg:col-span-7">
          {POINTS.map(([label, text]) => (
            <div key={label} className="flex gap-5 py-5">
              <dt className="w-24 shrink-0 pt-0.5 font-mono text-sm text-iris">{label}</dt>
              <dd className="leading-relaxed text-subtle">{text}</dd>
            </div>
          ))}
        </dl>
      </div>
    </section>
  );
}
