import { ask, choices } from "./app.js";
import { make } from "./page.js";

async function show() {
  const { lists_ready, apps, ...rest } = await ask("state");
  showApps(apps);
  for (const [name, value] of Object.entries({ ...rest, ...(await choices()) }))
    for (const field of document.getElementsByName(name))
      if (field.type === "checkbox") field.checked = value;
      else if (field.type === "radio") field.checked = field.value === String(value);
      else field.value = value;
  document.getElementById("lists").textContent = lists_ready
    ? "Also says no to cookie banners and closes offers that open by themselves."
    : "The block lists are not here yet. Start Rove again to use them.";
}

document.addEventListener("change", async ({ target }) => {
  if (target.form) return;
  const value = target.type === "checkbox" ? target.checked : target.value;
  if (target.name in (await choices())) await chrome.storage.local.set({ [target.name]: value });
  else await ask(`set/${target.name}/${value}`);
  await show();
});

document.getElementById("more").addEventListener("click", () => ask("more"));

let looking;
function showApps(apps) {
  const row = ({ key, name, connected }) => {
    const button = make("button", { textContent: connected ? "Disconnect" : "Cancel" });
    button.addEventListener("click", async () => showApps((await ask(`disconnect/${key}`)).apps));
    const state = connected
      ? "Connected"
      : name === "Claude Code"
        ? "Waiting. Run the copied command in a terminal, then start Claude Code."
        : "Waiting. Paste the copied text into the MCP settings of the app, then start the app.";
    return make("div", { className: "row" }, make("div", {}, name, make("p", { textContent: state })), button);
  };
  document.getElementById("apps").replaceChildren(...apps.map(row));
  clearTimeout(looking);
  if (apps.some((app) => !app.connected)) looking = setTimeout(async () => showApps((await ask("state")).apps), 1500);
}

const COPIED = {
  claude: (command) => `claude mcp remove --scope user rove 2>/dev/null; claude mcp add --scope user rove -- ${command.join(" ")}`,
  other: ([command, ...args]) => JSON.stringify({ mcpServers: { rove: { command, args } } }, null, 2),
};
// A second click copies the same text again. It makes no second app.
const made = {};
for (const button of document.querySelectorAll("[data-connect]")) {
  const app = button.dataset.connect;
  const text = button.textContent;
  button.addEventListener("click", async () => {
    let { apps, mcp } = await ask("state");
    if (!apps.some(({ key, connected }) => key === made[app] && !connected)) {
      ({ apps } = await ask(`connect/${app}`));
      made[app] = apps.at(-1).key;
    }
    await navigator.clipboard.writeText(COPIED[app]([...mcp, "--key", made[app]]));
    showApps(apps);
    button.textContent = "Copied";
    setTimeout(() => (button.textContent = text), 2000);
  });
}

const FEEDBACK = "https://issues.soroi.dev/api/sdk/feedback?key=pk_6c97499f1e680638c8a00def986cc3fa";
const feedback = document.getElementById("feedback");
feedback.addEventListener("submit", async (event) => {
  event.preventDefault();
  const { kind, message, email } = Object.fromEntries(new FormData(feedback));
  const send = feedback.querySelector("button");
  const answer = document.getElementById("answer");
  send.disabled = true;
  answer.textContent = "Sending";
  const tags = { app: "rove", os: navigator.platform };
  const body = { kind, message, email: email || undefined, release: chrome.runtime.getManifest().version, tags };
  const stored = await fetch(FEEDBACK, { method: "POST", credentials: "omit", body: JSON.stringify(body) })
    .then((response) => response.json())
    .then(({ ok }) => ok, () => false);
  send.disabled = false;
  if (stored) feedback.reset();
  answer.textContent = stored
    ? "Thank you. The Soroi team got it."
    : "It did not go through. Your text is still here, so try again later.";
});

const clear = document.getElementById("clear");
let sure = false;
clear.addEventListener("click", async () => {
  if (!sure) {
    sure = true;
    clear.textContent = "Clear all of it?";
    setTimeout(() => {
      if (!sure) return;
      sure = false;
      clear.textContent = "Clear";
    }, 4000);
    return;
  }
  sure = false;
  clear.textContent = "Clearing";
  await chrome.browsingData.remove(
    { since: 0 },
    { cache: true, cacheStorage: true, cookies: true, downloads: true, fileSystems: true, formData: true, history: true, indexedDB: true, localStorage: true, serviceWorkers: true },
  );
  clear.textContent = "Cleared";
  setTimeout(() => (clear.textContent = "Clear"), 2000);
});

await show();
requestAnimationFrame(() => document.body.classList.remove("still"));
addEventListener("focus", show);
