// Page tools for the MCP server. Runs in a separate script world, so the page cannot see or change it.
(() => {
  // The warning about a wrong certificate and other error pages are for the person only.
  if (location.protocol === "chrome-error:") return;

  // Fields that were a password once stay secret after "show password" turns them into text fields.
  const wasPassword = new WeakSet();
  const watch = (root) =>
    new MutationObserver((changes) => {
      for (const c of changes) if (c.oldValue?.toLowerCase() === "password") wasPassword.add(c.target);
    }).observe(root, { subtree: true, attributes: true, attributeFilter: ["type"], attributeOldValue: true });
  watch(document);
  const watchedRoots = new WeakSet();

  function isSecret(el) {
    if (!el.matches("input,textarea")) return false;
    if (el.type === "password" || wasPassword.has(el)) return true;
    if (/password|one-time-code|cc-/i.test(el.autocomplete)) return true;
    if (/passw|pwd|parool|salasõna|cvc|cvv|card.?n(o|um)|(^|[^a-z])t?otp([^a-z]|$)|(sms|verification).?code/i.test(`${el.name} ${el.id}`)) return true;
    return getComputedStyle(el).webkitTextSecurity !== "none";
  }

  // Removes the values of secret fields from any text, also when the page prints them somewhere else.
  const secrets = new Set();
  function collectSecrets(root) {
    for (const el of root.querySelectorAll("input,textarea")) if (el.value.length > 3 && isSecret(el)) secrets.add(el.value);
    for (const el of root.querySelectorAll("*")) {
      const inner = el.shadowRoot ?? (el.tagName === "IFRAME" && el.contentDocument);
      if (inner) collectSecrets(inner);
    }
  }
  // Keeps a password that a script moves or removes later.
  document.addEventListener("change", (e) => {
    const el = e.composedPath()[0];
    if (el.value?.length > 3 && isSecret(el)) secrets.add(el.value);
  }, true);
  function scrub(text) {
    collectSecrets(document);
    for (const s of [...secrets].sort((a, b) => b.length - a.length)) text = text.replaceAll(s, "[hidden]").replaceAll(encodeURIComponent(s), "[hidden]");
    return text;
  }

  if (window !== top) return;

  const refs = new Map();
  const names = new WeakMap();
  let next = 1;
  function refOf(el) {
    let ref = names.get(el);
    if (!ref) {
      ref = `e${next++}`;
      names.set(el, ref);
      refs.set(ref, new WeakRef(el));
    }
    return ref;
  }

  function find(ref) {
    const el = refs.get(ref)?.deref();
    if (!el?.isConnected) throw new Error(`No element ${ref} on this page now. Take a new snapshot.`);
    return el;
  }

  const INTERACTIVE =
    'a[href],button,input:not([type="hidden"]),select,textarea,summary,[contenteditable=""],[contenteditable="true"],[onclick],' +
    ["button", "link", "checkbox", "radio", "switch", "tab", "menuitem", "option", "combobox", "textbox", "searchbox", "slider"]
      .map((r) => `[role="${r}"]`)
      .join();
  const SKIP = "script,style,noscript,template,svg,canvas,head,meta,link";

  const squash = (text) => text.replace(/\s+/g, " ").trim();
  const cut = (text, max) => (text.length > max ? `${text.slice(0, max)}…` : text);

  function role(el) {
    const given = el.getAttribute("role");
    if (given) return given;
    const tag = el.tagName.toLowerCase();
    if (tag === "a") return "link";
    if (tag === "select") return "select";
    if (tag === "textarea" || el.isContentEditable) return "textbox";
    if (tag === "input")
      return { checkbox: "checkbox", radio: "radio", button: "button", submit: "button", reset: "button", image: "button", range: "slider", file: "file" }[
        el.type
      ] ?? "textbox";
    return "button";
  }

  function name(el) {
    const by = el.getAttribute("aria-labelledby");
    const labelled = by && by.split(/\s+/).map((id) => el.getRootNode().getElementById?.(id)?.textContent ?? "").join(" ");
    const own = /^(input|select|textarea)$/i.test(el.tagName)
      ? el.labels?.[0]?.textContent || el.placeholder || (/^(button|submit|reset)$/.test(el.type) ? el.value || el.type : "") || el.alt || el.name
      : el.isContentEditable
        ? ""
        : el.innerText || el.querySelector?.("img[alt]")?.alt;
    return cut(squash(labelled || el.getAttribute("aria-label") || own || el.title || ""), 100);
  }

  function state(el) {
    const parts = [];
    if (isSecret(el)) parts.push(el.value ? "secret, filled" : "secret, empty");
    else if (el.tagName === "SELECT") parts.push(`value="${cut(squash(el.selectedOptions[0]?.text ?? ""), 60)}"`);
    else if (el.isContentEditable) parts.push(`value="${cut(squash(el.innerText), 100)}"`);
    else if (role(el) === "textbox" && el.value) parts.push(`value="${cut(squash(el.value), 100)}"`);
    if (el.checked || el.getAttribute("aria-checked") === "true") parts.push("checked");
    if (el.disabled || el.getAttribute("aria-disabled") === "true") parts.push("disabled");
    if (el.getAttribute("aria-expanded")) parts.push(el.getAttribute("aria-expanded") === "true" ? "open" : "closed");
    if (el.getAttribute("aria-selected") === "true") parts.push("selected");
    return parts.length ? ` (${parts.join(", ")})` : "";
  }

  function lines() {
    const out = [];
    let text = "";
    const flush = () => {
      const line = squash(text);
      if (line) out.push(`- ${cut(line, 600)}`);
      text = "";
    };
    const walk = (node) => {
      if (node.nodeType === Node.TEXT_NODE) {
        text += node.data;
        return;
      }
      if (node.nodeType !== Node.ELEMENT_NODE || node.matches(SKIP) || node.getAttribute("aria-hidden") === "true") return;
      const style = getComputedStyle(node);
      if (style.display === "none") return;
      const invisible = style.visibility !== "visible";
      if (!invisible && node.matches(INTERACTIVE)) {
        flush();
        const href = node.tagName === "A" ? ` -> ${cut(node.origin === location.origin ? node.pathname + node.search + node.hash : node.href, 150)}` : "";
        out.push(`- ${role(node)} "${name(node)}" [${refOf(node)}]${state(node)}${href}`);
        if (node.tagName === "SELECT") out.push(`  options: ${cut([...node.options].map((o) => squash(o.text)).join(" | "), 400)}`);
        return;
      }
      if (/^H[1-6]$/.test(node.tagName)) {
        flush();
        if (!node.querySelector(INTERACTIVE)) {
          if (!invisible) out.push(`${"#".repeat(+node.tagName[1])} ${cut(squash(node.innerText), 200)}`);
          return;
        }
      }
      if (node.tagName === "LABEL" && node.control) {
        // The field shows this text as its name.
        flush();
        node.querySelectorAll(INTERACTIVE).forEach(walk);
        return;
      }
      if (node.tagName === "IMG") {
        if (node.alt) text += ` [image: ${node.alt}] `;
        return;
      }
      if (node.tagName === "IFRAME") {
        flush();
        const inner = node.contentDocument?.body;
        if (inner) walk(inner);
        else if (node.src) out.push(`- frame from another site, not read: ${cut(node.src, 150)}`);
        return;
      }
      const cell = style.display === "table-cell";
      const block = !cell && !/^(inline|contents)/.test(style.display);
      if (block) flush();
      if (node.shadowRoot) {
        if (!watchedRoots.has(node.shadowRoot)) {
          watchedRoots.add(node.shadowRoot);
          watch(node.shadowRoot);
        }
        node.shadowRoot.childNodes.forEach(walk);
      } else if (node.tagName === "SLOT" && node.assignedNodes().length) node.assignedNodes().forEach(walk);
      else if (invisible) [...node.children].forEach(walk);
      else node.childNodes.forEach(walk);
      if (block) flush();
      else if (cell && node.nextElementSibling) text += " | ";
    };
    if (document.body) walk(document.body);
    flush();
    return out;
  }

  const describe = (el) => `${role(el)} "${name(el)}"`;

  globalThis.rove = {
    scrub,

    isShown: () => document.visibilityState === "visible",

    // The extension answers cookie banners. It cancels this event while one is still open.
    bannerIsOpen: () => !document.dispatchEvent(new Event("rove-banner", { cancelable: true })),

    snapshot(from) {
      const all = lines();
      const max = 300;
      const part = all.slice(from, from + max);
      if (from + max < all.length) part.push(`(${all.length - from - max} more lines, call snapshot with from=${from + max})`);
      return scrub(part.join("\n"));
    },

    click(ref) {
      const el = find(ref);
      if (el.disabled) throw new Error(`${describe(el)} is disabled.`);
      if (el.type === "file") throw new Error("File uploads are not available to AI apps.");
      el.scrollIntoView({ block: "center", behavior: "instant" });
      const box = el.getBoundingClientRect();
      const [clientX, clientY] = [box.x + box.width / 2, box.y + box.height / 2];
      const hit = el.getRootNode().elementFromPoint(clientX, clientY);
      const covered = hit && !el.contains(hit) && !hit.contains(el) && !el.labels?.length;
      const text = scrub(describe(el));
      const init = { bubbles: true, cancelable: true, composed: true, view: window, clientX, clientY, button: 0 };
      el.dispatchEvent(new PointerEvent("pointerdown", { ...init, pointerType: "mouse", isPrimary: true }));
      el.dispatchEvent(new MouseEvent("mousedown", init));
      el.focus?.();
      el.dispatchEvent(new PointerEvent("pointerup", { ...init, pointerType: "mouse", isPrimary: true }));
      el.dispatchEvent(new MouseEvent("mouseup", init));
      el.click();
      return `Clicked ${text}.${covered ? " Another element covers it, so a person could not click it." : ""}`;
    },

    type(ref, value, submit) {
      const el = find(ref);
      if (el.disabled || el.readOnly) throw new Error(`${describe(el)} cannot be edited.`);
      el.scrollIntoView({ block: "center", behavior: "instant" });
      el.focus();
      if (el.tagName === "SELECT") {
        const option = [...el.options].find((o) => squash(o.text) === value || o.value === value);
        if (!option) throw new Error(`No option "${value}" in ${describe(el)}.`);
        el.value = option.value;
      } else if (/^(INPUT|TEXTAREA)$/.test(el.tagName) && !/^(checkbox|radio|file|button|submit)$/.test(el.type)) {
        // React and others replace the value setter of a field. The original one makes them see the change.
        const proto = el.tagName === "INPUT" ? HTMLInputElement.prototype : HTMLTextAreaElement.prototype;
        Object.getOwnPropertyDescriptor(proto, "value").set.call(el, value);
      } else if (el.isContentEditable) {
        getSelection().selectAllChildren(el);
        document.execCommand("insertText", false, value);
      } else throw new Error(`${describe(el)} takes no text.`);
      el.dispatchEvent(new InputEvent("input", { bubbles: true, composed: true, inputType: "insertReplacementText" }));
      el.dispatchEvent(new Event("change", { bubbles: true }));
      const text = scrub(describe(el));
      if (submit) {
        const key = { key: "Enter", code: "Enter", keyCode: 13, bubbles: true, cancelable: true, composed: true };
        if (el.dispatchEvent(new KeyboardEvent("keydown", key))) el.form?.requestSubmit();
        el.dispatchEvent(new KeyboardEvent("keyup", key));
      }
      return `Typed into ${text}${submit ? " and pressed Enter" : ""}.`;
    },
  };
})();
