// Runs next to passkeys-page.js in the extension's own world. It passes passkey requests from
// that script to the extension and the answers back. It reads nothing on the page.
(() => {
  const TAG = "soroi-secrets-passkey";

  window.addEventListener("message", async (event) => {
    const msg = event.data;
    if (event.source !== window || !msg || msg.tag !== TAG || msg.dir !== "extension") return;
    const id = String(msg.id);
    if (msg.kind === "abort") {
      chrome.runtime.sendMessage({ type: "passkey-abort", id }).catch(() => undefined);
      return;
    }
    if (msg.kind !== "create" && msg.kind !== "get") return;
    let answer;
    try {
      answer = await chrome.runtime.sendMessage({ type: "passkey", kind: msg.kind, id, request: String(msg.request) });
    } catch {
      answer = null;
    }
    window.postMessage({ tag: TAG, dir: "page", id, answer: answer || { fallback: true } }, "/");
  });
})();
