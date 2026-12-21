import soroiLogo from "~/assets/soroi.svg";
import { AUTH, REPO, SOROI } from "./links";

const LINKS: [string, string][] = [
  [SOROI, "Web apps"],
  [REPO, "Source"],
  [`${REPO}/releases`, "Releases"],
  [AUTH, "Soroi Auth"],
];

export function Footer() {
  return (
    <footer className="flex flex-wrap items-center justify-between gap-4 border-t border-line pt-6 text-sm text-fg-subtle">
      <span className="flex items-center gap-2">
        <img src={soroiLogo} alt="" className="size-5 rounded" />
        Soroi Desktop. MIT license.
      </span>
      <span className="flex gap-5">
        {LINKS.map(([href, label]) => (
          <a key={href} href={href} className="hover:text-fg">
            {label}
          </a>
        ))}
      </span>
    </footer>
  );
}
