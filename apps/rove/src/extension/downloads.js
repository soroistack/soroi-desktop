import { make } from "./page.js";

const list = document.getElementById("list");
const size = (bytes) => (bytes < 1e6 ? `${Math.ceil(bytes / 1e3)} KB` : `${(bytes / 1e6).toFixed(1)} MB`);

function about({ state, paused, exists, bytesReceived, totalBytes, fileSize, url }) {
  if (state === "in_progress") {
    const all = totalBytes > 0 ? ` of ${size(totalBytes)}` : "";
    return `${paused ? "Paused" : "Downloading"}, ${size(bytesReceived)}${all}`;
  }
  if (state === "interrupted") return "Did not finish";
  const from = new URL(url).host;
  return exists ? [size(Math.max(fileSize, 0)), from].filter(Boolean).join(", ") : "The file is gone";
}

function row(item) {
  const { id, filename, url, state, exists } = item;
  const button = (text, action) => {
    const element = make("button", { textContent: text });
    element.addEventListener("click", action);
    return element;
  };
  const buttons = make("div", { className: "buttons" });
  if (state === "in_progress") buttons.append(button("Cancel", () => chrome.downloads.cancel(id)));
  if (state === "complete" && exists)
    buttons.append(button("Open", () => chrome.downloads.open(id)), button("Show in folder", () => chrome.downloads.show(id)));
  if (state !== "in_progress") buttons.append(button("Remove from list", () => chrome.downloads.erase({ id })));
  const name = filename.split("/").pop() || url;
  return make("div", { className: "item" }, make("div", { className: "text" }, make("strong", { textContent: name }), make("p", { textContent: about(item) })), buttons);
}

let timer;
async function show() {
  clearTimeout(timer);
  const all = await chrome.downloads.search({ orderBy: ["-startTime"], limit: 200 });
  // Files from private windows leave no trace here.
  const items = all.filter(({ incognito }) => !incognito);
  list.replaceChildren(...items.map(row));
  if (!items.length) list.append(make("p", { className: "empty", textContent: "No downloads yet." }));
  if (items.some(({ state }) => state === "in_progress")) timer = setTimeout(show, 1000);
}

document.getElementById("folder").addEventListener("click", () => chrome.downloads.showDefaultFolder());
for (const event of ["onCreated", "onChanged", "onErased"]) chrome.downloads[event].addListener(show);
await show();
requestAnimationFrame(() => document.body.classList.remove("still"));
