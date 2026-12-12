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

// Passkeys need a script in every https page, so they are off until the person turns them on
// from the toolbar button's menu. That grants the host permission and registers the scripts.
const PASSKEY_ORIGINS = ["https://*/*", "http://localhost/*"];
const PASSKEY_SCRIPTS = [
  { id: "passkeys-page", js: ["passkeys-page.js"], world: "MAIN" },
  { id: "passkeys-bridge", js: ["passkeys-bridge.js"] },
].map((script) => ({ ...script, matches: PASSKEY_ORIGINS, runAt: "document_start", allFrames: false }));
const passkeyRequests = new Map();

const passkeysAllowed = () => chrome.permissions.contains({ origins: PASSKEY_ORIGINS });

async function syncPasskeyScripts() {
  const on = await passkeysAllowed();
  const ids = PASSKEY_SCRIPTS.map((script) => script.id);
  const registered = await chrome.scripting.getRegisteredContentScripts({ ids });
  if (on && registered.length < ids.length) {
    if (registered.length) await chrome.scripting.unregisterContentScripts({ ids: registered.map((r) => r.id) });
    await chrome.scripting.registerContentScripts(PASSKEY_SCRIPTS);
  } else if (!on && registered.length) {
    await chrome.scripting.unregisterContentScripts({ ids: registered.map((r) => r.id) });
  }
  chrome.contextMenus.update("passkeys", { checked: on }, () => void chrome.runtime.lastError);
  return on;
}

async function setPasskeys(on) {
  // The browser asks the person. It must be the first call after the click.
  if (on) await chrome.permissions.request({ origins: PASSKEY_ORIGINS });
  else await chrome.permissions.remove({ origins: PASSKEY_ORIGINS });
  await syncPasskeyScripts();
}

const textBytes = (text) => new TextEncoder().encode(text);

function toB64url(bytes) {
  let text = "";
  for (const b of new Uint8Array(bytes)) text += String.fromCharCode(b);
  return btoa(text).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

// The WebAuthn rule: the RP id is the page's host or a parent domain of it.
function rpAllowed(rpId, url) {
  const host = url.hostname;
  const secure = url.protocol === "https:" || (url.protocol === "http:" && host === "localhost");
  if (!secure || !rpId) return false;
  return host === rpId || (rpId.includes(".") && host.endsWith(`.${rpId}`));
}

const pageError = (name, message) => ({ ok: false, error: name, message });

// Builds clientDataJSON from the tab's real origin, never from what the page says, and sends
// only its hash to the app. The app signs; the key never leaves it.
async function passkey(msg, sender) {
  if (!sender.tab || sender.frameId !== 0 || !sender.url) return { fallback: true };
  const url = new URL(sender.url);
  const origin = url.origin;
  const request = JSON.parse(msg.request);
  const rpId = String(request.rpId || url.hostname).toLowerCase();
  if (!rpAllowed(rpId, url)) return pageError("SecurityError", "This site may not use that passkey domain.");
  const clientDataJSON = JSON.stringify({
    type: msg.kind === "create" ? "webauthn.create" : "webauthn.get",
    challenge: request.challenge,
    origin,
    crossOrigin: false,
  });
  const clientDataHash = toB64url(await crypto.subtle.digest("SHA-256", textBytes(clientDataJSON)));
  const requestId = toB64url(crypto.getRandomValues(new Uint8Array(12)));
  const key = `${sender.tab.id}:${msg.id}`;
  passkeyRequests.set(key, requestId);
  const appRequest =
    msg.kind === "create"
      ? {
          type: "passkeyCreate",
          requestId,
          origin,
          rpId,
          rpName: String(request.rpName || ""),
          user: request.user,
          algorithms: request.algorithms,
          exclude: request.exclude,
          clientDataHash,
        }
      : { type: "passkeyGet", requestId, origin, rpId, allow: request.allow, clientDataHash };
  let answer;
  try {
    answer = await ask(appRequest);
  } catch {
    // No app, or it closed: the browser's own dialog takes over.
    return { fallback: true };
  } finally {
    passkeyRequests.delete(key);
  }
  if (answer.ok) return { ...answer, clientDataJSON: toB64url(textBytes(clientDataJSON)) };
  if (answer.fallback) return { fallback: true };
  if (answer.excluded) return pageError("InvalidStateError", answer.error);
  if (!answer.cancelled) await showError(sender.tab.id, answer.error || "Secrets could not use the passkey.");
  return pageError("NotAllowedError", answer.error);
}

function abortPasskey(msg, sender) {
  const requestId = sender.tab && passkeyRequests.get(`${sender.tab.id}:${msg.id}`);
  if (requestId) ask({ type: "passkeyCancel", requestId }).catch(() => undefined);
}

chrome.runtime.onMessage.addListener((msg, sender, sendResponse) => {
  if (sender.id !== chrome.runtime.id || !msg) return false;
  if (msg.type === "passkey") {
    passkey(msg, sender).then(sendResponse, () => sendResponse({ fallback: true }));
    return true;
  }
  if (msg.type === "passkey-abort") abortPasskey(msg, sender);
  return false;
});

function createMenus() {
  const documentUrlPatterns = ["http://*/*", "https://*/*"];
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({ id: "fill", title: "Fill with Secrets", contexts: ["page", "editable"], documentUrlPatterns });
    chrome.contextMenus.create({ id: "generate", title: "Generate password", contexts: ["editable"], documentUrlPatterns });
    chrome.contextMenus.create({ id: "save", title: "Save this login", contexts: ["page", "editable"], documentUrlPatterns });
    chrome.contextMenus.create({ id: "passkeys", title: "Use Secrets for passkeys", type: "checkbox", contexts: ["action"] });
    syncPasskeyScripts();
  });
}

chrome.runtime.onInstalled.addListener(createMenus);
chrome.runtime.onStartup.addListener(createMenus);
chrome.permissions.onAdded.addListener(() => syncPasskeyScripts());
chrome.permissions.onRemoved.addListener(() => syncPasskeyScripts());

chrome.action.onClicked.addListener((tab) => run("fill", tab));

chrome.commands.onCommand.addListener(async (command, tab) => {
  if (command !== "fill") return;
  if (!tab) [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  run("fill", tab);
});

chrome.contextMenus.onClicked.addListener((info, tab) => {
  if (info.menuItemId === "passkeys") {
    setPasskeys(info.checked).catch(() => syncPasskeyScripts());
    return;
  }
  if (!(info.menuItemId in actions)) return;
  if (info.frameId) {
    if (tab) showError(tab.id, "Secrets fills only the main page, not embedded frames.");
    return;
  }
  run(info.menuItemId, tab);
});

chrome.tabs.onRemoved.addListener((tabId) => forget(tabId));
