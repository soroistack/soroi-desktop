import { Section } from "./Section";

const ROWS = [
  { label: "Read a file", nib: "3 ms", neovim: "230 ms" },
  { label: "Read it in colour", nib: "70 ms", neovim: "230 ms" },
  { label: "Open a million lines", nib: "90 ms", neovim: "320 ms" },
  { label: "Slowest keys", nib: "6 ms", neovim: "23 ms" },
  { label: "Memory", nib: "9 MB", neovim: "32 MB" },
];

export function NibSpeed() {
  return (
    <Section
      id="speed"
      title="Three times faster than Neovim with plugins"
      text={
        <p>
          The tools are part of Nib, so it has no plugins to load when you open a file. Text comes first and the colours
          follow.
        </p>
      }
    >
      <table className="w-full border-y border-line text-left">
        <thead className="text-sm text-fg-subtle">
          <tr className="border-b border-line">
            <th className="py-3 font-normal">
              <span className="sr-only">Measure</span>
            </th>
            <th className="py-3 font-normal">Nib</th>
            <th className="py-3 font-normal">Neovim with plugins</th>
          </tr>
        </thead>
        <tbody className="divide-y divide-line">
          {ROWS.map((row) => (
            <tr key={row.label}>
              <th className="py-4 pr-4 font-medium">{row.label}</th>
              <td className="py-4 pr-4 font-display text-xl font-medium whitespace-nowrap tabular-nums sm:text-3xl">{row.nib}</td>
              <td className="py-4 font-display text-xl whitespace-nowrap text-fg-muted tabular-nums sm:text-3xl">{row.neovim}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="pt-4 text-sm text-pretty text-fg-subtle">
        Our test on 28 December 2026: Nib 0.1.0 and Neovim 0.12.7 on a Linux laptop with an Intel i7-1260P. Neovim ran our
        own setup of about 35 plugins for the same work: language servers, completion, search, git and a file tree. The
        times are medians of two rounds with 10 to 20 starts each. The slowest keys are the slowest 5 percent while typing
        in a file of 10,000 lines. Memory is for a small file, without the language server. Neovim without plugins is
        faster than Nib: it shows a file in colour in 15 ms. With the million lines open it also needs less memory, 89 MB
        with plugins against 104 MB in Nib.
      </p>
    </Section>
  );
}
