import { Section } from "./Section";

const ROWS = [
  { label: "Time", rove: "15 s", chrome: "62 s" },
  { label: "Tokens", rove: "12,500", chrome: "21,000" },
];

export function RoveTest() {
  return (
    <Section
      id="ai-test"
      title="Four times faster for AI"
      text={
        <p>
          Rove gives an AI app the text of a page, with menus, ads and repeated links left out. It needs no screenshots,
          and one call can open a page and find a fact on it.
        </p>
      }
    >
      <table className="w-full border-y border-line text-left">
        <thead className="text-sm text-fg-subtle">
          <tr className="border-b border-line">
            <th className="py-3 font-normal">
              <span className="sr-only">Measure</span>
            </th>
            <th className="py-3 font-normal">Rove</th>
            <th className="py-3 font-normal">Claude in Chrome</th>
          </tr>
        </thead>
        <tbody className="divide-y divide-line">
          {ROWS.map((row) => (
            <tr key={row.label}>
              <th className="py-5 pr-4 font-medium">{row.label}</th>
              <td className="py-5 pr-4 font-display text-2xl font-medium tabular-nums sm:text-4xl">{row.rove}</td>
              <td className="py-5 font-display text-2xl text-fg-muted tabular-nums sm:text-4xl">{row.chrome}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="pt-4 text-sm text-pretty text-fg-subtle">
        Our test on 28 December 2026: Claude Opus 5.6 read a news article, found a product in a web shop and looked up two
        facts on Wikipedia. The numbers are the average of three new chats in each browser. The Claude in Chrome extension
        ran in Brave, and its waits for permission are not counted. Most of the difference in tokens is the browser tools,
        which load once per chat.
      </p>
    </Section>
  );
}
