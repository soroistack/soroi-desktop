import { ask } from "./app.js";

const list = document.getElementById("sites");
const reopen = document.getElementById("reopen");

function icon(url) {
  const image = new Image();
  image.src = chrome.runtime.getURL(`_favicon/?pageUrl=${encodeURIComponent(url)}&size=32`);
  image.alt = "";
  return image;
}

// Without the pages of Rove, and without the store that Chromium puts here before the person was there.
const isSite = ({ url }) => /^https?:/.test(url) && !url.startsWith("https://chrome.google.com/");
const sites = (await chrome.topSites.get()).filter(isSite);

for (const { url, title } of sites.slice(0, 8)) {
  const link = document.createElement("a");
  link.href = url;
  const name = document.createElement("span");
  name.textContent = title || url;
  const host = document.createElement("small");
  host.textContent = new URL(url).host.replace(/^www\./, "");
  link.append(icon(url), name, host);
  list.append(link);
}

const isNewTab = (url) => url === "chrome://newtab/" || url === chrome.runtime.getURL("newtab.html");
const { started, space } = await ask("state");
const label = document.getElementById("space");
label.hidden = !space;
label.textContent = `Logins of ${space}`;

// The tabs of the last time. Chromium keeps a window with one tab as a tab. The time is in seconds, and 0 after a crash.
async function lastTabs() {
  const old = (await chrome.sessions.getRecentlyClosed()).filter(({ lastModified }) => lastModified * 1000 < started);
  const together = old.filter(({ lastModified }) => Math.abs(old[0].lastModified - lastModified) < 3).reverse();
  return together.flatMap(({ window, tab }) => window?.tabs ?? tab).filter(({ url }) => !isNewTab(url));
}

async function showReopen() {
  const tabs = await lastTabs();
  reopen.hidden = !tabs.length;
  const pages = new Map(tabs.map(({ url }) => [URL.parse(url).host, url]));
  const name = tabs.length === 1 ? tabs[0].title || tabs[0].url : `${tabs.length} tabs from last time`;
  const text = document.createElement("span");
  text.textContent = `Reopen ${name}`;
  reopen.replaceChildren(text, ...[...pages.values()].slice(0, 6).map(icon));
}

// With several windows, Chromium opens the tabs in the first one.
async function bringHere(windowId, tabs) {
  const groups = new Set();
  for (const { id, groupId, pinned, windowId: from } of tabs) {
    if (from === windowId || groups.has(groupId)) continue;
    if (groupId === -1) {
      await chrome.tabs.move(id, { windowId, index: -1 });
      if (pinned) await chrome.tabs.update(id, { pinned });
    } else {
      groups.add(groupId);
      await chrome.tabGroups.move(groupId, { windowId, index: -1 });
    }
  }
}

reopen.addEventListener("click", async () => {
  reopen.disabled = true;
  const { front } = await chrome.storage.session.get("front");
  const own = await chrome.tabs.getCurrent();
  const before = await chrome.tabs.query({});
  const restored = [];
  let shown;
  for (const { sessionId, url } of await lastTabs()) {
    const { tab } = await chrome.sessions.restore(sessionId);
    restored.push(tab);
    if (url === front) shown = tab.id;
  }
  // With the first tab of a group, Chromium also opens its own saved copy of the whole group.
  const groups = new Set(restored.map(({ groupId }) => groupId).filter((id) => id !== -1));
  const known = new Set([...before, ...restored].map(({ id }) => id));
  const copies = (await chrome.tabs.query({})).filter(({ id, groupId }) => groups.has(groupId) && !known.has(id));
  await chrome.tabs.remove(copies.map(({ id }) => id));
  await bringHere(own.windowId, restored);
  // The other windows show the same tab as before.
  await Promise.all(before.filter(({ active }) => active).map(({ id }) => chrome.tabs.update(id, { active: true })));
  if (shown) await chrome.tabs.update(shown, { active: true });
  await chrome.tabs.remove(own.id);
});
chrome.sessions.onChanged.addListener(showReopen);
showReopen();
