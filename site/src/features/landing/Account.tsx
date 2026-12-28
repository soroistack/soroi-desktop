import { FactList } from "./FactList";
import { SOROI } from "./links";
import { Section } from "./Section";

const POINTS: [string, string][] = [
  ["Local", "Settings and caches stay in your home folder. Nothing about how you use the apps is collected."],
  ["Network", "An app goes online only for its job: a calendar feed, the Arch news, a question for Claude. And for crash reports."],
  [
    "Crashes",
    "When an app crashes, it sends a crash report to the Soroi team on its next start: the error, where in the code it happened, the app version and your system. No files and nothing you typed. Turn it off with Send crash reports in the app, or with crash_reports=false in its settings file.",
  ],
  [
    "Feedback",
    "Send feedback in the app sends the bug report or idea you write, with your e-mail if you add it, the app version and your system. Only when you press Send.",
  ],
  ["Sync", "Notes and Dayglass save on your computer first. Both sync with your Soroi workspace once you connect it in Settings."],
];

export function Account() {
  return (
    <Section
      id="account"
      title="No account"
      text={
        <p>
          The apps work on their own, with nothing to sign up for. Only Chat and Photos need a Soroi account, because
          they work with what is there. The apps that hold your data will also sync with{" "}
          <a href={SOROI} className="text-fg underline underline-offset-4">
            Soroi
          </a>
          , if you want them to.
        </p>
      }
    >
      <FactList facts={POINTS} />
    </Section>
  );
}
