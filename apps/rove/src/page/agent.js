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
  function* elements(root) {
    for (const el of root.querySelectorAll("*")) {
      yield el;
      const inner = el.shadowRoot ?? (el.tagName === "IFRAME" && el.contentDocument);
      if (inner) yield* elements(inner);
    }
  }
  function collectSecrets() {
    for (const el of elements(document)) if (el.value?.length > 3 && isSecret(el)) secrets.add(el.value);
  }
  // Keeps a password that a script moves or removes later.
  document.addEventListener("change", (e) => {
    const el = e.composedPath()[0];
    if (el.value?.length > 3 && isSecret(el)) secrets.add(el.value);
  }, true);
  function scrub(text) {
    collectSecrets();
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

  function labelOf(el) {
    const label = el.labels?.[0]?.cloneNode(true);
    label?.querySelectorAll("select,textarea").forEach((field) => field.remove());
    return squash(label?.textContent ?? "");
  }

  function name(el) {
    const by = el.getAttribute("aria-labelledby");
    const labelled = by && by.split(/\s+/).map((id) => el.getRootNode().getElementById?.(id)?.textContent ?? "").join(" ");
    const own = /^(input|select|textarea)$/i.test(el.tagName)
      ? labelOf(el) || el.placeholder || (/^(button|submit|reset)$/.test(el.type) ? el.value || el.type : "") || el.alt || el.name
      : el.isContentEditable
        ? ""
        : el.innerText || el.querySelector?.('img[alt]:not([alt=""])')?.alt || el.querySelector?.("[title]")?.title;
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

  const REGION = 'nav,header,footer,aside,[role="navigation"],[role="banner"],[role="contentinfo"],[role="complementary"]';
  const REGION_NAME = /(^|[-_ ])(nav|navbar|navigation|menu|header|footer|sidebar)([-_ ]|$)/i;
  const FIELD = 'input:not([type="hidden"],[type="checkbox"],[type="radio"],[type="range"]),textarea';
  const FOLD_FROM = 60;

  // A menu or a footer is one line with an id. The AI app can open it, and most of the time it does not need it.
  function isFoldable(el) {
    if (!el.matches(REGION) && !REGION_NAME.test(`${el.id} ${el.getAttribute("class") ?? ""}`)) return false;
    return el.querySelectorAll(INTERACTIVE).length > 5 && !el.querySelector('h1,main,article,[role="main"],[role="dialog"]');
  }

  function folded(el) {
    const parts = [...el.querySelectorAll(INTERACTIVE)].filter(
      (part) => !part.matches(FIELD) && part.checkVisibility({ visibilityProperty: true }),
    );
    if (!parts.length) return;
    const names = new Set(parts.map((part) => cut(name(part), 30)).filter(Boolean));
    if (!names.size) return;
    return `[${refOf(el)}] menu with ${parts.length} items: ${cut([...names].join(", "), 120)}`;
  }

  const PROSE = 150;
  // A link in a text, like [e12 the timetable].
  const INLINE = /\[(e\d+) ([^\]]*)\]/g;

  // Each line has its text and the number of links in it. Links come in long lists, and texts are what a page is about.
  function lines({ root = document.body, fold = false, urls = false, refs = false } = {}) {
    const out = [];
    const seen = new Set();
    const links = new Map();
    let text = "";
    let prefix = "";
    const add = (line, count = 0, isButton = false) => {
      // The text under a picture often starts like the description of the picture.
      const image = out.at(-1)?.text.match(/^\(image: (.*)\)$/)?.[1];
      if (image && line.startsWith(image)) out.pop();
      out.push({ text: prefix + line, links: count, isButton });
    };
    const flush = () => {
      let line = cut(squash(text), 4000);
      text = "";
      const plain = squash(line.replace(INLINE, ""));
      if (!/[\p{L}\p{N}]/u.test(line)) return;
      const count = plain ? 0 : (line.match(INLINE)?.length ?? 0);
      const label = line.replace(INLINE, "$2");
      if (count === 1) {
        // A picture and its title often lead to the same page.
        const { href } = find(line.match(/e\d+/)[0]);
        const other = links.get(href);
        if (other && (other.startsWith(label) || label.startsWith(other))) return;
        links.set(href, label);
      } else if (label.length > 20) {
        // Pages often have the same text again for phones or for screen readers.
        if (seen.has(label)) return;
        seen.add(label);
      }
      // Nobody follows most links of a long text, and `find` gives their ids.
      if (plain.length > PROSE && !refs) line = line.replace(INLINE, "$2");
      else if (count === 1) line = line.replace(INLINE, "[$1] $2");
      add(line, count);
    };
    const addLink = (el, isInline) => {
      const label = name(el).replaceAll("[", "(").replaceAll("]", ")");
      const isAnchor = el.hash && el.pathname === location.pathname && el.closest("h1,h2,h3,h4,h5,h6");
      if (!urls && (!label || isAnchor)) return;
      // Skip links are only for keyboards.
      if (!urls && el.hash && el.pathname === location.pathname && el.getBoundingClientRect().width <= 1) return;
      if (!isInline && !urls && /^https?:/.test(label)) {
        flush();
        add(label);
        return;
      }
      const path = el.origin === location.origin ? el.pathname + el.search + el.hash : el.href;
      const more = state(el) + (urls ? ` -> ${cut(path, 300)}` : "");
      if (!isInline) flush();
      text += ` [${refOf(el)} ${label}]${more} `;
      if (!isInline) flush();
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
      const isInline = /^(inline|contents)/.test(style.display);
      if (!invisible && node.matches(INTERACTIVE)) {
        if (node.tagName === "A" && role(node) === "link") return addLink(node, isInline);
        const label = name(node);
        const isButton = role(node) === "button";
        if (fold && !label && isButton) return;
        if (fold && node.disabled && seen.has(`disabled ${label}`)) return;
        if (node.disabled) seen.add(`disabled ${label}`);
        flush();
        add(`[${refOf(node)}] ${role(node)} "${label}"${state(node)}`, 0, isButton && !node.closest('form,dialog,[role="dialog"]'));
        if (node.tagName === "SELECT") add(`  options: ${cut([...node.options].map((o) => squash(o.text)).join(" | "), 400)}`);
        return;
      }
      if (fold && node !== root && !invisible && isFoldable(node)) {
        flush();
        const line = folded(node);
        if (line) add(line);
        // A few fields are a search. Many are filters.
        const fields = node.querySelectorAll(FIELD);
        if (fields.length < 4) fields.forEach(walk);
        return;
      }
      if (/^H[1-6]$/.test(node.tagName)) {
        flush();
        prefix = `${"#".repeat(+node.tagName[1])} `;
        node.childNodes.forEach(walk);
        flush();
        prefix = "";
        return;
      }
      if (node.tagName === "LABEL" && node.control) {
        // The field shows this text as its name.
        flush();
        node.querySelectorAll(INTERACTIVE).forEach(walk);
        return;
      }
      if (node.tagName === "IMG") {
        if (node.alt) text += ` (image: ${cut(node.alt, 100)}) `;
        return;
      }
      if (node.tagName === "BR") {
        const cell = node.parentElement.closest("td,th");
        if (cell && cell.textContent.length < 80) text += " ";
        else flush();
        return;
      }
      if (node.tagName === "IFRAME") {
        flush();
        const inner = node.contentDocument?.body;
        if (inner) walk(inner);
        else if (node.src) add(`frame from another site, not read: ${cut(node.src, 80)}`);
        return;
      }
      const cell = style.display === "table-cell";
      const block = !cell && !isInline;
      // The cells of a row stay in one line.
      const inCell = block && node.tagName !== "TR" && node.parentElement?.closest("td,th") && !node.querySelector("p,li,tr,h1,h2,h3,h4");
      if (block && !inCell) flush();
      if (node.shadowRoot) {
        if (!watchedRoots.has(node.shadowRoot)) {
          watchedRoots.add(node.shadowRoot);
          watch(node.shadowRoot);
        }
        node.shadowRoot.childNodes.forEach(walk);
      } else if (node.tagName === "SLOT" && node.assignedNodes().length) node.assignedNodes().forEach(walk);
      else if (invisible) [...node.children].forEach(walk);
      else node.childNodes.forEach(walk);
      if (inCell) text += " ";
      else if (block) flush();
      else if (cell && node.nextElementSibling && /\S/.test(text)) text += " | ";
    };
    if (root) walk(root);
    flush();
    return out;
  }

  const MAX_SIZE = 8000;
  const MAX_LINKS = 20;
  const ARTICLE = 1500;

  // The start of the page. A list of links ends soon, and after an article sooner.
  // An article is there to read, so it has no buttons and no ids for the links in its text.
  function part(all, from, refs) {
    let [size, links, texts, shortInARow] = [0, 0, 0, 0];
    let end = from;
    for (; end < all.length; end++) {
      const { text, links: count } = all[end];
      size += text.length;
      links += count;
      // Links weigh more, because short lines can also be a table or code.
      shortInARow += count ? 2 : 1;
      const { length } = text.replace(INLINE, "");
      if (!count && length > 80) {
        texts += length;
        shortInARow = 0;
      }
      if (size > MAX_SIZE || links > MAX_LINKS || (texts > ARTICLE && shortInARow > 12)) break;
    }
    if (end === from) end++;
    const isArticle = texts > ARTICLE && !refs;
    let some = all.slice(from, end);
    const buttons = isArticle ? some.filter((line) => line.isButton).length : 0;
    if (isArticle) some = some.filter((line) => !line.isButton);
    const shown = some.map(({ text }) => (isArticle ? text.replace(INLINE, "$2") : text));
    if (buttons) shown.push(`(${buttons} buttons: snapshot with find="button")`);
    if (end < all.length) shown.push(`(${all.length - end} more lines: snapshot with from=${end}, or find="words")`);
    return shown.join("\n");
  }

  // The lines with one of the words, which "|" separates. A long text has only the part around them.
  function matches(words, urls) {
    const parts = words.toLowerCase().split("|").map(squash).filter(Boolean);
    return lines({ urls, refs: true }).flatMap((line) => {
      const text = line.text.replace(INLINE, (link, _, label) => (parts.some((part) => label.toLowerCase().includes(part)) ? link : label));
      const lower = text.toLowerCase();
      let shown = -1;
      return parts
        .map((part) => lower.indexOf(part))
        .filter((at) => at >= 0)
        .sort((a, b) => a - b)
        .flatMap((at) => {
          if (at < shown) return [];
          const start = Math.max(0, at - 200);
          shown = at + 300;
          return [{ ...line, text: (start ? "…" : "") + text.slice(start, shown) + (shown < text.length ? "…" : "") }];
        });
    });
  }

  const isLong = () => document.querySelectorAll(INTERACTIVE).length > FOLD_FROM;
  const address = () => location.pathname + location.search;

  const NOTHING = "Nothing changed on the page.";

  // What the page had before a click, so the answer has only what is new.
  let before;
  let scrolled;
  function remember() {
    scrolled = undefined;
    before = { address: address(), lines: new Set(lines().map((line) => line.text)) };
  }

  function changes() {
    const now = lines().map((line) => line.text);
    const added = now.filter((line) => !before.lines.has(line));
    if (added.length > 40) return;
    const kept = new Set(now);
    const id = (line) => line.match(/^\[e\d+\]/)?.[0];
    const changed = new Set(added.map(id));
    const gone = [...before.lines].filter((line) => !kept.has(line) && !(id(line) && changed.has(id(line))));
    const parts = added.length ? ["Changed on the page:", cut(added.join("\n"), MAX_SIZE / 2)] : [];
    if (gone.length) parts.push(`Gone: ${cut(gone.map((line) => cut(line, 60)).join(" / "), 300)}`);
    return parts.join("\n") || NOTHING;
  }

  // The time since the page changed last, or nothing while it is not there yet.
  let changedAt = performance.now();
  new MutationObserver(() => (changedAt = performance.now())).observe(document, { childList: true, subtree: true, characterData: true });

  // Shows the person where the AI app works. In a tab in the background nobody sees it, so no time is lost there.
  const GLIDE = 250;
  const STAY = 8000;
  let cursor;
  function makeCursor() {
    const host = document.createElement("div");
    host.popover = "manual";
    host.ariaHidden = "true";
    host.style.cssText = "all:initial;position:fixed;inset:0 auto auto 0;overflow:visible;pointer-events:none;transition:opacity 300ms";
    const draw = (name, attributes) => {
      const el = document.createElementNS("http://www.w3.org/2000/svg", name);
      for (const [key, value] of Object.entries(attributes)) el.setAttribute(key, value);
      return el;
    };
    const arrow = draw("svg", { width: 24, height: 24, viewBox: "0 0 24 24" });
    arrow.style.cssText = "display:block;transform-origin:2px 2px;filter:drop-shadow(0 1px 3px rgb(0 0 0 / .35))";
    arrow.append(draw("path", { d: "M2 2 L8.5 20.5 L11.8 12.3 L20 9 Z", fill: "#7d5fb2", stroke: "#fff", "stroke-width": 2, "stroke-linejoin": "round" }));
    const label = document.createElement("span");
    label.style.cssText =
      "position:absolute;left:18px;top:20px;padding:2px 8px;border-radius:6px;background:#7d5fb2;color:#fff;font:500 12px/18px Geist,system-ui,sans-serif;white-space:nowrap";
    host.attachShadow({ mode: "closed" }).append(arrow, label);
    return { host, arrow, label, x: innerWidth / 2, y: innerHeight / 2, timer: 0 };
  }

  function centerOf(el) {
    let box = el.getBoundingClientRect();
    let [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
    for (let frame = el.ownerDocument.defaultView.frameElement; frame; frame = frame.ownerDocument.defaultView.frameElement) {
      box = frame.getBoundingClientRect();
      x += box.x;
      y += box.y;
    }
    return { x, y };
  }

  async function show(text, el) {
    if (document.visibilityState !== "visible") return;
    cursor ??= makeCursor();
    const { host, label, x, y } = cursor;
    if (el) Object.assign(cursor, centerOf(el));
    label.textContent = text;
    if (!host.isConnected) document.documentElement.append(host);
    // Opened again, it is also over a dialog that the page opened since.
    host.togglePopover(false);
    host.togglePopover(true);
    host.style.opacity = 1;
    clearTimeout(cursor.timer);
    cursor.timer = setTimeout(() => (host.style.opacity = 0), STAY);
    const place = (x, y) => `${x}px ${y}px`;
    host.style.translate = place(cursor.x, cursor.y);
    if (!el || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    host.animate({ translate: [place(x, y), place(cursor.x, cursor.y)] }, { duration: GLIDE, easing: "ease-out" });
    await new Promise((done) => setTimeout(done, GLIDE));
    cursor.arrow.animate({ scale: [1, 0.75, 1] }, 200);
  }

  const bring = (el) => el.scrollIntoView({ block: "center", behavior: "instant" });

  function canScroll(el) {
    if (el.scrollHeight <= el.clientHeight + 1) return false;
    const { overflowY } = getComputedStyle(el);
    if (el !== document.scrollingElement) return /auto|scroll/.test(overflowY);
    return overflowY !== "hidden" && getComputedStyle(document.body).overflowY !== "hidden";
  }

  // The list around the element. Without one, the page, or in an app with a fixed frame the list in the middle.
  function scroller(el) {
    const page = document.scrollingElement;
    if (!el && canScroll(page)) return page;
    let at = el ?? document.elementFromPoint(innerWidth / 2, innerHeight / 2);
    while (at && !canScroll(at)) at = at.parentElement ?? at.getRootNode().host;
    return at ?? [...elements(document)].filter(canScroll).sort((a, b) => b.clientHeight * b.clientWidth - a.clientHeight * a.clientWidth)[0] ?? page;
  }

  const newLines = () => lines().map((line) => line.text).filter((line) => !before.lines.has(line));
  function afterScroll() {
    const added = newLines();
    const left = (scrolled.scrollHeight - scrolled.scrollTop - scrolled.clientHeight) / scrolled.clientHeight;
    const place = left < 0.05 ? "This is the end." : `${left.toFixed(1)} screens are left below.`;
    [before, scrolled] = [];
    return `${place}\n${added.length ? `New on the page:\n${cut(added.join("\n"), MAX_SIZE)}` : "Nothing new on the page."}`;
  }

  // What a picture must not show: secret fields, and frames that the text leaves out too.
  let covered = [];

  const describe = (el) => `${role(el)} "${cut(name(el), 40)}"`;

  // A site can keep one field per window, and the open window comes last.
  function pictureField() {
    const fields = [...elements(document)].filter(
      (el) => el.tagName === "INPUT" && el.type === "file" && !el.disabled && (!el.accept || /image|\.(png|jpe?g)/i.test(el.accept)),
    );
    const field = fields.findLast((el) => el.closest("dialog,[role=dialog]")) ?? fields.at(-1);
    if (field) return field;
    const focused = document.activeElement;
    if (focused?.isContentEditable || focused?.tagName === "TEXTAREA") return focused;
    throw new Error("The page has no field for a picture now. First open the window or menu that adds one.");
  }

  globalThis.rove = {
    scrub,

    isShown: () => document.visibilityState === "visible",

    // The extension answers cookie banners. It cancels this event while one is still open.
    bannerIsOpen: () => !document.dispatchEvent(new Event("ROVE_SIGNAL-banner", { cancelable: true })),

    // The time since the page changed last. Nothing: it is not there yet. Below zero: it is empty.
    quiet() {
      if (document.readyState === "loading") return null;
      return document.body?.innerText.trim() ? performance.now() - changedAt : -1;
    },

    snapshot({ from = 0, find: words, element, urls, isNew }) {
      show("Reading");
      if (words) {
        const found = matches(words, urls);
        if (found.length) return scrub(part(found, from, true));
        const nothing = `Nothing on the page has "${words}".`;
        return isNew ? `${nothing}\n${rove.snapshot({})}` : nothing;
      }
      const root = element && find(element);
      const text = scrub(part(lines({ root: root || document.body, fold: !root && isLong(), urls }), from, !!root || urls));
      return document.readyState === "loading" ? `${text}\n(The page is still loading.)` : text;
    },

    unchanged: () => (scrolled ? !newLines().length : before?.address === address() && changes() === NOTHING),

    // After a click: the new page, or what is new on the old one.
    result() {
      if (scrolled) return scrub(afterScroll());
      const text = before?.address === address() && changes();
      before = undefined;
      return text ? scrub(text) : rove.snapshot({});
    },

    async scroll(to, ref) {
      const el = ref ? find(ref) : undefined;
      remember();
      scrolled = scroller(el);
      if (el && !to) {
        bring(el);
        await show("Scrolling", el);
        return `Scrolled to ${scrub(describe(el))}.`;
      }
      const { scrollTop, scrollHeight, clientHeight } = scrolled;
      const top = { up: scrollTop - clientHeight * 0.9, top: 0, bottom: scrollHeight }[to] ?? scrollTop + clientHeight * 0.9;
      scrolled.scrollTo({ top, behavior: "instant" });
      await show("Scrolling");
      return "Scrolled.";
    },

    // The browser then moves the mouse to this place.
    async point(ref) {
      const el = find(ref);
      remember();
      bring(el);
      await show("Pointing", el);
      return { ...centerOf(el), text: scrub(describe(el)) };
    },

    // The browser then presses the key.
    async focus(ref) {
      const el = ref ? find(ref) : undefined;
      remember();
      if (el) bring(el);
      await show("Pressing a key", el);
      el?.focus();
    },

    async cover() {
      const text = lines().map((line) => line.text).join("\n");
      cursor?.host.remove();
      if (scrub(text) !== text) throw new Error("The page shows a password or a card number, so there is no picture of it.");
      for (const el of elements(document)) {
        const rule = isSecret(el) ? ["-webkit-text-security", "disc"] : el.tagName === "IFRAME" && !el.contentDocument && ["visibility", "hidden"];
        if (!rule) continue;
        covered.push([el, el.getAttribute("style")]);
        el.style.setProperty(...rule, "important");
      }
      await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
      return innerWidth * devicePixelRatio;
    },

    uncover() {
      for (const [el, style] of covered) style === null ? el.removeAttribute("style") : el.setAttribute("style", style);
      covered = [];
    },

    async click(ref) {
      const el = find(ref);
      if (el.disabled) throw new Error(`${describe(el)} is disabled.`);
      if (el.type === "file") throw new Error("File uploads are not available to AI apps.");
      remember();
      bring(el);
      await show("Clicking", el);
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

    async addPicture(ref, data, type) {
      const el = ref ? find(ref) : pictureField();
      const bytes = Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
      const files = new DataTransfer();
      files.items.add(new File([bytes], type === "image/png" ? "picture.png" : "picture.jpg", { type }));
      remember();
      await show("Adding a picture");
      if (el.type === "file") {
        el.files = files.files;
        el.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
        el.dispatchEvent(new Event("change", { bubbles: true }));
        return "Added the picture.";
      }
      // Some editors have no file field and take a pasted picture.
      el.focus();
      const paste = new ClipboardEvent("paste", { clipboardData: files, bubbles: true, cancelable: true, composed: true });
      if (el.dispatchEvent(paste)) throw new Error(`${describe(el)} takes no picture.`);
      return "Pasted the picture.";
    },

    async type(ref, value, submit) {
      const el = find(ref);
      if (el.disabled || el.readOnly) throw new Error(`${describe(el)} cannot be edited.`);
      remember();
      bring(el);
      await show("Typing", el);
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
