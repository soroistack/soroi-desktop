import { secretsPage } from "./page.js";

const HOST = "dev.soroi.secrets";
const MEMORY_MS = 2 * 60 * 1000;
const IDLE_MS = 30 * 1000;
const ERROR_MS = 5000;
const NOTHING_LEFT = "Nothing left to fill";
const INSTALL_TEXT = "Install the Secrets app and set up the browser in its Settings";

let connection = null;
const busyTabs = new Set();
const errorTimers = new Map();

function openConnection() {
  const port = chrome.runtime.connectNative(HOST);
  const conn = { port, pending: new Map(), nextId: 1, answered: false, idleTimer: null };

  port.onMessage.addListener((msg) => {
    conn.answered = true;
    const request = conn.pending.get(msg && msg.id);
    if (!request) return;
    conn.pending.delete(msg.id);
    request.resolve(msg);
    scheduleIdle(conn);
  });

  port.onDisconnect.addListener(() => {
    // Reading the error marks it as handled in Chrome. Firefox puts it on port.error.
    void (port.error || chrome.runtime.lastError);
    if (connection === conn) connection = null;
    clearTimeout(conn.idleTimer);
    // A host that never answered is most likely not installed or not allowed for this extension.
    const text = conn.answered ? "The Secrets app closed. Try again." : INSTALL_TEXT;
    for (const request of conn.pending.values()) request.reject(new Error(text));
    conn.pending.clear();
  });

  return conn;
}

// Closes an idle port so the host process exits and the worker can sleep.
function scheduleIdle(conn) {
  clearTimeout(conn.idleTimer);
  if (conn.pending.size > 0) return;
  conn.idleTimer = setTimeout(() => {
    if (conn.pending.size > 0) return;
    if (connection === conn) connection = null;
    conn.port.disconnect();
  }, IDLE_MS);
}

function ask(message) {
  if (!connection) connection = openConnection();
  const conn = connection;
  clearTimeout(conn.idleTimer);
  const id = conn.nextId++;
  return new Promise((resolve, reject) => {
    conn.pending.set(id, { resolve, reject });
    try {
      conn.port.postMessage({ id, ...message });
    } catch {
      conn.pending.delete(id);
      if (connection === conn) connection = null;
      reject(new Error(INSTALL_TEXT));
    }
  });
}

class Quiet extends Error {}

async function askApp(message) {
  const answer = await ask(message);
  if (answer.ok) return answer;
  if (answer.cancelled) throw new Quiet();
  throw new Error(answer.error || "The Secrets app could not do that.");
}

async function inPage(tabId, action, arg = null) {
  let results;
  try {
    results = await chrome.scripting.executeScript({ target: { tabId }, func: secretsPage, args: [action, arg] });
  } catch {
    throw new Error("Secrets cannot fill this page.");
  }
  const result = results && results[0] && results[0].result;
  if (!result) throw new Error("Secrets could not read this page.");
  if (!result.ok) throw new Error(result.error);
  return result;
}

async function scanPage(tabId) {
  const scan = await inPage(tabId, "scan");
  if (!/^https?:\/\//.test(scan.origin)) throw new Error("Secrets fills only http and https pages.");
  return scan;
}

const memoryKey = (tabId) => `memory:${tabId}`;

async function recall(tabId, origin) {
  const key = memoryKey(tabId);
  const memory = (await chrome.storage.session.get(key))[key];
  if (!memory || memory.origin !== origin || Date.now() - memory.at > MEMORY_MS) return null;
  return memory;
}

async function remember(tabId, origin, answer) {
  if (!answer.more) return forget(tabId);
  await chrome.storage.session.set({
    [memoryKey(tabId)]: { origin, itemId: answer.itemId, after: answer.step, token: answer.token, at: Date.now() },
  });
}

function forget(tabId) {
  return chrome.storage.session.remove(memoryKey(tabId));
}

async function fill(tabId) {
  const scan = await scanPage(tabId);
  const memory = await recall(tabId, scan.origin);
  const request = {
    type: "fill",
    origin: scan.origin,
    title: scan.title,
    page: scan.page,
    itemId: memory ? memory.itemId : null,
    after: memory ? memory.after : null,
    token: memory ? memory.token : null,
  };
  let answer;
  try {
    answer = await askApp(request);
  } catch (error) {
    if (!memory || error.message !== NOTHING_LEFT) throw error;
    // The remembered item is done. Open the picker now instead of on the next press.
    await forget(tabId);
    answer = await askApp({ ...request, itemId: null, after: null, token: null });
  }
  const filled = await inPage(tabId, "fill", { origin: scan.origin, step: answer.step, value: answer.value });
  await remember(tabId, scan.origin, answer);
  if (filled.copy) {
    await copyText(answer.value);
    await showNotice(tabId, "The 2FA code is copied. Paste it into the page.");
  }
}

// Chrome: a service worker has no clipboard, so an offscreen page copies. Firefox: the
// background is a page and copies itself.
async function copyText(text) {
  if (!chrome.offscreen) {
    await navigator.clipboard.writeText(text);
    return;
  }
  if (!(await chrome.offscreen.hasDocument())) {
    await chrome.offscreen.createDocument({
      url: "offscreen.html",
      reasons: ["CLIPBOARD"],
      justification: "Copy the 2FA code when the page has no code field",
    });
  }
  const answer = await chrome.runtime.sendMessage({ target: "offscreen", type: "copy", text });
  await chrome.offscreen.closeDocument();
  if (!answer || !answer.ok) throw new Error("Secrets could not copy the 2FA code.");
}

async function generate(tabId) {
  const scan = await scanPage(tabId);
  const answer = await askApp({ type: "generate", origin: scan.origin, title: scan.title, username: scan.username });
  await inPage(tabId, "newPassword", { origin: scan.origin, value: answer.value });
  await remember(tabId, scan.origin, answer);
}

async function save(tabId) {
  const scan = await scanPage(tabId);
  const login = await inPage(tabId, "read", { origin: scan.origin });
  await askApp({ type: "save", origin: scan.origin, title: scan.title, username: login.username, password: login.password });
}

const actions = { fill, generate, save };

async function run(action, tab) {
  if (!tab || tab.id === undefined || tab.id < 0) return;
  const tabId = tab.id;
  // A second press while the picker is open would open a second picker.
  if (busyTabs.has(tabId)) return;
  busyTabs.add(tabId);
  await clearError(tabId);
  try {
    await actions[action](tabId);
  } catch (error) {
    if (!(error instanceof Quiet)) await showError(tabId, error.message);
  } finally {
    busyTabs.delete(tabId);
  }
}

function showNotice(tabId, text) {
  return showError(tabId, text, { color: "#56949f", badge: "✓" });
}

async function showError(tabId, text, look = { color: "#b4637a", badge: "!" }) {
  try {
    await chrome.action.setBadgeBackgroundColor({ tabId, color: look.color });
    await chrome.action.setBadgeText({ tabId, text: look.badge });
    await chrome.action.setTitle({ tabId, title: `Secrets: ${text}` });
  } catch {
    return;
  }
  errorTimers.set(tabId, setTimeout(() => clearError(tabId), ERROR_MS));
}

async function clearError(tabId) {
  clearTimeout(errorTimers.get(tabId));
  errorTimers.delete(tabId);
  try {
    await chrome.action.setBadgeText({ tabId, text: "" });
    await chrome.action.setTitle({ tabId, title: chrome.runtime.getManifest().action.default_title });
  } catch {
    // The tab is gone.
  }
}

function createMenus() {
  const documentUrlPatterns = ["http://*/*", "https://*/*"];
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({ id: "fill", title: "Fill with Secrets", contexts: ["page", "editable"], documentUrlPatterns });
    chrome.contextMenus.create({ id: "generate", title: "Generate password", contexts: ["editable"], documentUrlPatterns });
    chrome.contextMenus.create({ id: "save", title: "Save this login", contexts: ["page", "editable"], documentUrlPatterns });
  });
}

chrome.runtime.onInstalled.addListener(createMenus);
chrome.runtime.onStartup.addListener(createMenus);

chrome.action.onClicked.addListener((tab) => run("fill", tab));

chrome.commands.onCommand.addListener(async (command, tab) => {
  if (command !== "fill") return;
  if (!tab) [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  run("fill", tab);
});

chrome.contextMenus.onClicked.addListener((info, tab) => {
  if (!(info.menuItemId in actions)) return;
  if (info.frameId) {
    if (tab) showError(tab.id, "Secrets fills only the main page, not embedded frames.");
    return;
  }
  run(info.menuItemId, tab);
});

chrome.tabs.onRemoved.addListener((tabId) => forget(tabId));
