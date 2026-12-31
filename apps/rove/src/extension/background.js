import { ask, choices } from "./app.js";

const lists = fetch("sites.json").then((file) => file.json());

async function applyChoices() {
  const { block_ads, skip_parts, new_titles, new_thumbnails } = await choices();
  await chrome.declarativeNetRequest.updateEnabledRulesets(
    block_ads ? { enableRulesetIds: ["ads"] } : { disableRulesetIds: ["ads"] },
  );
  const everywhere = { matches: ["<all_urls>"], allFrames: true, matchOriginAsFallback: true, runAt: "document_start" };
  const wanted = [];
  if (block_ads) {
    const { skip } = await lists;
    wanted.push({ ...everywhere, id: "hide", js: ["hide.js"], excludeMatches: skip.map((host) => `*://*.${host}/*`) });
    wanted.push({ ...everywhere, id: "banners", js: ["banners.js"] });
  }
  const youtube = {
    matches: ["https://www.youtube.com/*", "https://www.youtube-nocookie.com/*"],
    allFrames: true,
    runAt: "document_start",
  };
  const music = "https://music.youtube.com/*";
  if (block_ads) wanted.push({ ...youtube, matches: [...youtube.matches, music], id: "ads", js: ["ads.js"], world: "MAIN" });
  if (skip_parts) wanted.push({ ...youtube, id: "sponsors", js: ["sponsors.js"] });
  if (new_titles || new_thumbnails) wanted.push({ ...youtube, id: "titles", js: ["titles.js"] });
  const now = (await chrome.scripting.getRegisteredContentScripts()).map((script) => script.id);
  const extra = now.filter((id) => !wanted.some((script) => script.id === id));
  if (extra.length) await chrome.scripting.unregisterContentScripts({ ids: extra });
  await chrome.scripting.updateContentScripts(wanted.filter((script) => now.includes(script.id)));
  await chrome.scripting.registerContentScripts(wanted.filter((script) => !now.includes(script.id)));
}

// One change after the other, so two quick clicks cannot mix.
let work = Promise.resolve();
const apply = () => (work = work.then(applyChoices).catch(console.error));

const SWITCHES = ["block_ads", "skip_parts", "new_titles", "new_thumbnails"];
chrome.storage.onChanged.addListener((changes) => SWITCHES.some((name) => name in changes) && apply());

// Counts what was blocked, for the graph on a new tab. It keeps a number for each day and no addresses.
const DAYS = 30;
let blocked = 0;
let saving;
async function save() {
  const now = blocked;
  saving = undefined;
  blocked = 0;
  const today = new Date().toLocaleDateString("sv");
  const { total, since, days } = (await chrome.storage.local.get({ blocked: { total: 0, since: today, days: {} } })).blocked;
  days[today] = (days[today] ?? 0) + now;
  const kept = Object.entries(days).sort().slice(-DAYS);
  await chrome.storage.local.set({ blocked: { total: total + now, since, days: Object.fromEntries(kept) } });
}
chrome.webRequest.onErrorOccurred.addListener(
  ({ error }) => {
    if (error !== "net::ERR_BLOCKED_BY_CLIENT") return;
    blocked++;
    saving ??= setTimeout(save, 1000);
  },
  { urls: ["<all_urls>"] },
);

// Marks the tabs that AI apps use: the icon of the site gets a purple ring, also in tabs at the side.
const MARK = "#";
let marking = Promise.resolve();
const markAiTabs = () => (marking = marking.then(markNew).catch(console.error));
async function markNew() {
  const targets = await ask("ai-tabs");
  if (!targets.length) return;
  const { ai } = await chrome.storage.session.get({ ai: [] });
  const ids = (await chrome.debugger.getTargets()).filter(({ id }) => targets.includes(id)).map(({ tabId }) => tabId);
  await chrome.storage.session.set({ ai: [...ai, ...ids] });
  await Promise.all(ids.map(mark));
}

async function mark(id) {
  // Chromium saves a new icon a moment after it shows it.
  await new Promise((done) => setTimeout(done, 500));
  const { url, status, favIconUrl } = await chrome.tabs.get(id);
  if (status !== "complete" || favIconUrl?.endsWith(MARK) || !/^https?:/.test(url)) return;
  const icon = await fetch(chrome.runtime.getURL(`_favicon/?pageUrl=${encodeURIComponent(url)}&size=32`));
  const canvas = new OffscreenCanvas(32, 32);
  const draw = canvas.getContext("2d");
  draw.strokeStyle = "#b08cf0";
  draw.lineWidth = 3;
  draw.arc(16, 16, 14.5, 0, 2 * Math.PI);
  draw.stroke();
  draw.beginPath();
  draw.arc(16, 16, 10.5, 0, 2 * Math.PI);
  draw.clip();
  draw.drawImage(await createImageBitmap(await icon.blob()), 5.5, 5.5, 21, 21);
  const bytes = new Uint8Array(await (await canvas.convertToBlob()).arrayBuffer());
  const href = `data:image/png;base64,${btoa(String.fromCharCode(...bytes))}${MARK}`;
  await chrome.scripting.executeScript({ target: { tabId: id }, args: [href], func: setIcon });
}

function setIcon(href) {
  for (const link of document.querySelectorAll('link[rel~="icon" i]')) link.remove();
  document.head.append(Object.assign(document.createElement("link"), { rel: "icon", href }));
}

chrome.tabs.onUpdated.addListener(async (id, change) => {
  if (!change.favIconUrl && change.status !== "complete") return;
  const { ai } = await chrome.storage.session.get({ ai: [] });
  if (ai.includes(id)) await mark(id).catch(() => {});
});

// This also wakes the script while the page loads, so the hiding rules of the site are there in time.
chrome.webNavigation.onBeforeNavigate.addListener(({ frameId }) => {
  if (!frameId) markAiTabs();
});

chrome.commands.onCommand.addListener(async (_command, tab) => {
  const target = (await chrome.debugger.getTargets()).find(({ tabId }) => tabId === tab.id);
  await ask(`side-tabs/${target.id}`);
});

// The names of a host in the lists: a.b.ee, b.ee and ee.
const hostNames = (address) =>
  (URL.parse(address)?.hostname ?? "").split(".").map((_, at, parts) => parts.slice(at).join("."));

// `pick` gives the selectors to hide, from the lists and the names of the host.
async function hide(target, address, pick) {
  if (!(await choices()).block_ads) return;
  const all = await lists;
  const names = hostNames(address);
  const shown = new Set(names.flatMap((name) => all.show[name] ?? []));
  const css = pick(all, names).filter((s) => !shown.has(s)).map((s) => `${s}{display:none!important}`).join("\n");
  // The page can be gone again before the style arrives.
  if (css) await chrome.scripting.insertCSS({ target, origin: "USER", css }).catch(() => {});
}

chrome.webNavigation.onCommitted.addListener(({ tabId, frameId, url }) => {
  if (!/^https?:/.test(url)) return;
  hide({ tabId, frameIds: [frameId] }, url, ({ hide, skip, rest }, names) => [
    ...(names.some((name) => skip.includes(name)) ? [] : rest),
    ...names.flatMap((name) => hide[name] ?? []),
  ]);
});

// From hide.js: classes and ids that are new on a page. From banners.js: the question for the buttons of the site.
// From sponsors.js and titles.js: the question for the choices of the person.
chrome.runtime.onMessage.addListener((keys, { tab, documentId, origin }, answer) => {
  if (keys === "ai") {
    markAiTabs();
    return;
  }
  if (keys === "buttons") {
    lists.then(({ press }) => answer(hostNames(origin).flatMap((name) => press[name] ?? [])));
    return true;
  }
  if (keys === "choices") {
    choices().then(answer);
    return true;
  }
  if (tab) hide({ tabId: tab.id, documentIds: [documentId] }, origin, ({ keyed }) => keys.flatMap((key) => keyed[key] ?? []));
});

// Chromium does not tell which of the closed tabs was in front, so this keeps its address for the next start.
const kept = chrome.storage.session.get("front").then(async (now) => {
  if (!("front" in now)) await chrome.storage.session.set(await chrome.storage.local.get({ front: "" }));
});
async function keepFront() {
  await kept;
  const [tab] = await chrome.tabs.query({ active: true, lastFocusedWindow: true });
  if (tab?.url && tab.url !== "chrome://newtab/" && !tab.incognito) await chrome.storage.local.set({ front: tab.url });
}
chrome.tabs.onActivated.addListener(keepFront);
chrome.tabs.onUpdated.addListener((_id, { url }) => url && keepFront());

// The pages of Rove do not work in private windows, so the app opens a normal one.
chrome.action.onClicked.addListener(({ id, incognito }) =>
  incognito ? ask("settings") : chrome.tabs.update(id, { url: "rove://settings" }),
);

chrome.declarativeNetRequest.setExtensionActionOptions({ displayActionCountAsBadgeText: true });
chrome.action.setBadgeBackgroundColor({ color: "#3c7a85" });

// The demo has made-up numbers for the graph.
async function showSample(counts) {
  if ((await chrome.storage.local.get("blocked")).blocked) return;
  const date = new Date();
  const days = {};
  for (const count of counts.reverse()) {
    days[date.toLocaleDateString("sv")] = count;
    date.setDate(date.getDate() - 1);
  }
  const total = counts.reduce((sum, count) => sum + count, 0);
  await chrome.storage.local.set({ blocked: { total, since: Object.keys(days).at(-1), days } });
}

apply()
  .then(() => ask("state"))
  .then(({ sample }) => sample && showSample(sample))
  .then(() => ask("ready"));
