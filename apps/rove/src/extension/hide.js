// Tells the background script which classes and ids are on this page, and it hides what the lists have for them.
// All rules of the lists at once make every page and every frame slow to load.
(() => {
  const seen = new Set();
  const known = new Set();
  let fresh = [];
  let timer = 0;

  function add(key) {
    if (known.has(key)) return;
    known.add(key);
    fresh.push(key);
  }

  function note(el) {
    const names = el.getAttribute("class");
    if (names && !seen.has(names)) {
      seen.add(names);
      for (const name of names.split(/\s+/)) if (name) add(`.${name}`);
    }
    const id = el.getAttribute("id");
    if (id) add(`#${id}`);
  }

  function noteAll(el) {
    note(el);
    if (el.firstElementChild) el.querySelectorAll("[class],[id]").forEach(note);
  }

  function send() {
    timer = 0;
    chrome.runtime.sendMessage(fresh).catch(() => {});
    fresh = [];
  }

  new MutationObserver((changes) => {
    const added = new Set();
    for (const change of changes) {
      if (change.type === "attributes") note(change.target);
      else {
        const nodes = change.addedNodes;
        for (let at = 0; at < nodes.length; at++) if (nodes[at].nodeType === 1) added.add(nodes[at]);
      }
    }
    for (const el of added) if (!added.has(el.parentNode)) noteAll(el);
    if (fresh.length && !timer) timer = setTimeout(send, known.size === fresh.length ? 0 : 50);
  }).observe(document, { childList: true, subtree: true, attributes: true, attributeFilter: ["class", "id"] });
  if (document.documentElement) noteAll(document.documentElement);
})();
