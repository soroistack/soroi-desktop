import { icon, make } from "./page.js";

const list = document.getElementById("list");
const find = document.getElementById("find");
const day = new Intl.DateTimeFormat(undefined, { weekday: "long", day: "numeric", month: "long" });
const clock = new Intl.DateTimeFormat(undefined, { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });

function row({ url, title, lastVisitTime }) {
  const remove = make("button", { textContent: "Remove", className: "quiet" });
  remove.addEventListener("click", () => chrome.history.deleteUrl({ url }));
  return make(
    "div",
    { className: "item" },
    make("time", { textContent: clock.format(lastVisitTime) }),
    icon(url),
    make("a", { href: url, target: "_top", className: "text" }, make("span", { textContent: title || url }), make("small", { textContent: new URL(url).host })),
    remove,
  );
}

async function show() {
  const visits = await chrome.history.search({ text: find.value, startTime: 0, maxResults: 300 });
  const parts = [];
  let last;
  for (const visit of visits.filter(({ url }) => /^(https?|file):/.test(url))) {
    const date = day.format(visit.lastVisitTime);
    if (date !== last) parts.push(make("h2", { textContent: date }));
    last = date;
    parts.push(row(visit));
  }
  list.replaceChildren(...parts);
  if (!parts.length) list.append(make("p", { className: "empty", textContent: find.value ? "Nothing found." : "No history yet." }));
}

find.addEventListener("input", show);
chrome.history.onVisited.addListener(show);
chrome.history.onVisitRemoved.addListener(show);
await show();
requestAnimationFrame(() => document.body.classList.remove("still"));
