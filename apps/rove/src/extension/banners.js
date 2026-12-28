// Answers cookie banners with "reject" or "essential only". It never clicks "accept all".
// A banner without such a button is hidden, so the site gets no consent.
(() => {
  const REJECT_BUTTONS = [
    "#onetrust-reject-all-handler",
    ".ot-pc-refuse-all-handler",
    "#CybotCookiebotDialogBodyButtonDecline",
    "#CybotCookiebotDialogBodyLevelButtonLevelOptinDeclineAll",
    "#didomi-notice-disagree-button",
    ".didomi-continue-without-agreeing",
    '[data-testid="uc-deny-all-button"]',
    "#uc-btn-deny-banner",
    "#truste-consent-required",
    ".fc-cta-do-not-consent",
    ".cm-btn-decline",
    ".cn-decline",
    ".cky-btn-reject",
    ".cmplz-deny",
    "[data-cookie-refuse]",
    ".iubenda-cs-reject-btn",
    ".cc-deny",
    "#tarteaucitronAllDenied2",
    "#axeptio_btn_dismiss",
    '[data-tid="banner-decline"]',
    "#cookiescript_reject",
    "#shopify-pc__banner__btn-decline",
  ].join(",");

  const REJECT =
    /\b(reject|decline|refuse|deny|disagree|do not (accept|consent)|don't accept|continue without|jätka ilma|jatka ilman|fortsätt utan|fortsett uten|fortsæt uden|weiter ohne|continuar sin|continua senza|kontynuuj bez|turpināt bez|tęsti be|keeldu|keeldun|hylkää|kieltäydy|avvis|afvis|neka|ablehnen|refuser|continuer sans|rechazar|rifiuta|weiger|weigeren|odrzuć|noraidīt|atmesti)|отклонить/i;
  // "Reject and subscribe" starts an order.
  const COSTS_MONEY = /subscri|suscri|abonn|abbon|abonen|abo\b|prenumer|subskry|tilaa|tellimus|\bpay\b|[€$£]/i;
  const ESSENTIAL =
    /\b(necessary|essential|required|strictly|vajalik|vajalikud|hädavajalik|välttämätt|nödvändig|nødvendig|notwendig|erforderlich|nécessaire|essentiel|necesari|esencial|necessari|noodzakelijk|niezbędn|nepieciešam|būtin)|необходим/i;
  const MAY_REFUSE = new RegExp(`${REJECT.source}|${ESSENTIAL.source}`, "i");
  const ALL = /\b(all|everything|kõik|kõigi|kõigiga|kaikki|alla|alle|allen|tout|tous|toutes|todo|todas|tutti|tutte|wszystk|visas|visus)\b|все/i;
  const ACCEPT = /accept|agree|allow|nõustu|luba|hyväksy|sallin|godkänn|godta|accepter|akzept|zustimm|einverstanden|aceptar|accetta|akceptuj|zgadzam|piekrīt|sutink|соглас|принять/i;
  const ABOUT_COOKIES = /cookie|küpsis|eväste|kakor|ciasteczk|slapuk|sīkdat|куки/i;
  const NAMED = '[id*="cookie" i],[class*="cookie" i],[id*="consent" i],[class*="consent" i],[id*="gdpr" i],[class*="gdpr" i]';
  const CONTAINER = `${NAMED},[class*="cmp-" i],[id*="cmp" i],[role="dialog"],[role="alertdialog"],dialog,[aria-modal="true"]`;
  const TEXT_FIELD = 'input:not([type]),input[type="text"],input[type="email"],input[type="tel"],input[type="password"],textarea';

  const label = (el) => (el.innerText || el.textContent || el.value || el.getAttribute("aria-label") || "").trim();

  function refuses(text) {
    if (!text || text.length > 60 || COSTS_MONEY.test(text)) return false;
    if (REJECT.test(text)) return true;
    return ESSENTIAL.test(text) && !ALL.test(text);
  }

  // Many consent tools draw their banner in an open shadow root.
  function roots() {
    const found = [document];
    for (const el of document.body?.children ?? []) if (el.shadowRoot) found.push(el.shadowRoot);
    for (const el of document.querySelectorAll("#usercentrics-root,#usercentrics-cmp-ui"))
      if (el.shadowRoot && !found.includes(el.shadowRoot)) found.push(el.shadowRoot);
    return found;
  }

  const shown = (el) => el.isConnected && el.checkVisibility({ visibilityProperty: true });

  function floats(el) {
    for (let e = el; e && e !== document.body && e !== document.documentElement; e = e.parentElement)
      if (/fixed|sticky/.test(getComputedStyle(e).position) || e.matches('dialog,[aria-modal="true"]')) return true;
    return false;
  }

  // Logins, payments and site headers often have a link to a cookie policy. That does not make them a banner.
  function asksAboutCookies(el) {
    let text = el.textContent;
    if (!ABOUT_COOKIES.test(text)) return false;
    // A box with a long text is a part of the page. Many banners have a long policy in them that is hidden.
    if (text.length > 8000 && el.innerText.length > 4000) {
      boxes.delete(el);
      return false;
    }
    if ([...(el.closest("form") ?? el).querySelectorAll(TEXT_FIELD)].some(shown)) return false;
    if (el.matches(NAMED)) return true;
    for (const link of el.querySelectorAll("a")) text = text.replace(link.textContent, () => "");
    return ABOUT_COOKIES.test(text);
  }

  // Elements that can be a banner. Each part of the page is searched when it is new, because all of it takes long.
  const boxes = new Set();
  function note(el) {
    if (el.matches(CONTAINER)) boxes.add(el);
    if (el.firstElementChild) for (const inside of el.querySelectorAll(CONTAINER)) boxes.add(inside);
  }

  function banners() {
    const found = [];
    for (const root of roots())
      for (const el of root === document ? boxes : root.querySelectorAll(CONTAINER)) {
        if (!el.isConnected) boxes.delete(el);
        else if (el === document.body || el === document.documentElement || found.some((f) => f.contains(el))) continue;
        else if (asksAboutCookies(el) && (root !== document || floats(el) || !shown(el))) found.push(el);
      }
    // Consent tools like Sourcepoint fill a whole frame with the banner.
    if (window !== top && document.body && asksAboutCookies(document.body)) found.push(document.body);
    // Google and YouTube send new visitors to a page that only asks about cookies.
    if (/^consent\.(google|youtube)\./.test(location.hostname) && document.body) found.push(document.body);
    return found;
  }

  // Some sites load again after the answer and keep the hidden button. A click on it would load them forever.
  const isReload = performance.getEntriesByType("navigation")[0]?.type === "reload";
  const canAnswer = (el) => !isReload || shown(el);

  // The lists name the button for some sites. Some of them name "accept all", and Rove does not press that.
  const NAMED_REJECT = /reject|declin|deny|refus|necess|essential|mandatory|ablehn/i;
  let listed = [];
  chrome.runtime.sendMessage("buttons").then((buttons) => {
    listed = buttons.filter((selector) => selector.split(">>>").every((part) => CSS.supports(`selector(${part})`)));
    if (listed.length) schedule(0);
  }, () => {});
  // `a >>> b` is b in the shadow root of a.
  const find = (selector) => selector.split(">>>").reduce((el, part) => el && (el.shadowRoot ?? el).querySelector(part), document);
  function listedButton() {
    for (const selector of listed) {
      const el = find(selector);
      if (!el || !canAnswer(el)) continue;
      const text = label(el);
      const named = NAMED_REJECT.test(selector.replace(/:not\([^)]*\)/g, ""));
      if (refuses(text) || (named && ![ALL, ACCEPT, COSTS_MONEY].some((words) => words.test(text)))) return el;
    }
  }

  function rejectButton() {
    const button = listedButton();
    if (button) return button;
    for (const root of roots()) {
      const known = [...root.querySelectorAll(REJECT_BUTTONS)].find(canAnswer);
      if (known) return known;
    }
    let essential = null;
    for (const banner of banners().filter(canAnswer))
      for (const el of banner.querySelectorAll('button,[role="button"],a,input[type="button"],input[type="submit"]')) {
        // `label` makes the page wait for its layout.
        if (!MAY_REFUSE.test(`${el.textContent} ${el.value} ${el.getAttribute("aria-label")}`)) continue;
        const text = label(el);
        // A link to another page, like "Necessary cookies", is information and not an answer.
        if (!refuses(text) || (el.tagName === "A" && /^https?:/.test(el.href) && !el.getAttribute("href").startsWith("#"))) continue;
        if (REJECT.test(text)) return el;
        essential ??= el;
      }
    return essential;
  }

  function unlockScroll() {
    for (const el of [document.documentElement, document.body]) {
      const style = getComputedStyle(el);
      if (/hidden|clip/.test(style.overflowY)) el.style.setProperty("overflow-y", "auto", "important");
      if (style.position === "fixed") el.style.setProperty("position", "static", "important");
    }
  }

  // The dark layer that some sites put behind their banner.
  function backdrops() {
    const found = [];
    for (const el of document.querySelectorAll("body > *, body > * > *")) {
      const box = el.getBoundingClientRect();
      const covers = box.width >= innerWidth * 0.95 && box.height >= innerHeight * 0.95;
      if (covers && getComputedStyle(el).position === "fixed" && el.textContent.trim().length < 20 && !el.querySelector("video,canvas,iframe,img"))
        found.push(el);
    }
    return found;
  }

  function hide(banner) {
    for (const el of [banner, ...backdrops()]) el.style.setProperty("display", "none", "important");
  }

  let clicks = 0;
  let clickedAt = 0;
  const started = Date.now();
  const FIRST = 4000;

  // A search takes long on a long page, so searches get at most a tenth of the time.
  let restUntil = 0;
  function search(work) {
    const from = performance.now();
    work();
    const now = performance.now();
    restUntil = now + 10 * (now - from);
  }
  const rest = () => Math.max(0, restUntil - performance.now());

  // Makes a new banner see-through before the page is drawn, so it does not flash up before the answer.
  let isWaiting = false;
  const covered = new Set();
  function coverSoon() {
    if (isWaiting) return;
    isWaiting = true;
    const draw = () => requestAnimationFrame(() => search(cover));
    if (rest()) setTimeout(draw, rest());
    else draw();
  }
  function cover() {
    isWaiting = false;
    if (Date.now() - started > FIRST || !document.body) return;
    const found = banners();
    for (const el of found.some(shown) ? [...found, ...backdrops()] : found) {
      if (covered.has(el) || el === document.body) continue;
      covered.add(el);
      el.style.setProperty("transition", "none", "important");
      el.style.setProperty("opacity", "0", "important");
    }
  }
  cover();
  setTimeout(() => {
    for (const el of covered) {
      el.style.removeProperty("opacity");
      el.style.removeProperty("transition");
    }
  }, FIRST + 500);
  // The MCP server waits with a snapshot while this is true.
  document.addEventListener("ROVE_SIGNAL-banner", (question) => {
    if (Date.now() - started < FIRST && banners().some(shown)) question.preventDefault();
  });

  function check() {
    // The buttons work only after the scripts of the page have run.
    if (document.readyState === "loading") return;
    // A second click while the first one is still being sent makes some sites refuse both.
    const button = clicks < 3 && Date.now() - clickedAt > 2000 && rejectButton();
    if (button) {
      clicks++;
      clickedAt = Date.now();
      button.click();
      setTimeout(clean, 700);
      return;
    }
    // Late scripts add their buttons after the banner. Hide a banner only after that time.
    if (clicks || Date.now() - started > 2500) clean();
  }

  function clean() {
    const found = banners();
    const open = found.filter((b) => shown(b) && b !== document.body);
    open.forEach(hide);
    if (!found.length) return;
    // The lists can hide a banner that locked the page. A hidden dialog with cookie settings locks nothing.
    const isLong = () => Math.max(document.documentElement.scrollHeight, document.body.scrollHeight) > innerHeight * 1.5;
    if (open.length || clicks || (found.some((b) => b.querySelector('button,[role="button"]')) && isLong())) unlockScroll();
  }

  // In a busy page, a question about its layout makes it wait. The page is idle after it drew a frame.
  const whenIdle = (work) => requestIdleCallback(work, { timeout: 500 });
  let timer = 0;
  const schedule = (delay) => {
    if (!timer) timer = setTimeout(() => whenIdle(() => ((timer = 0), search(check))), Math.max(delay, rest()));
  };
  const observer = new MutationObserver((changes) => {
    const added = new Set();
    for (const change of changes) for (const node of change.addedNodes) if (node.nodeType === 1) added.add(node);
    for (const el of added) if (!added.has(el.parentNode)) note(el);
    coverSoon();
    schedule(250);
  });
  observer.observe(document, { childList: true, subtree: true });
  schedule(0);
  document.addEventListener("DOMContentLoaded", () => setTimeout(check));
  setTimeout(() => {
    // An element can also get its name after it was new.
    note(document.documentElement);
    schedule(0);
  }, 2600);
  setTimeout(() => {
    observer.disconnect();
    boxes.clear();
  }, 20000);

  // The rest closes windows with an offer or a newsletter that open over the page when the person did not click.
  const CLOSE_OFFER = "rove-close-offer";
  if (window !== top) {
    addEventListener("message", ({ data, source }) => {
      if (data === CLOSE_OFFER && source === parent) document.querySelector('[external-event="offer-close-modal"]')?.click();
    });
    return;
  }

  const OFFER =
    /newsletter|subscribe|special offer|limited offer|% off|discount code|uudiskir|eripakkumi|erihin|digitellimus|sooduskood|uutiskirje|erikoistarjous|nyhetsbrev|specialerbjudande|sonderangebot|infolettre|offre spéciale|oferta especial|jaunumu vēstul|naujienlaišk|рассылк|скидк/i;
  // Piano shows the offers of many news sites in such a frame. Its login has another one.
  const OFFER_FRAME = 'iframe[id^="offer_"],iframe[src*="/checkout/offer/show"]';
  const AGE = /\b(18|21)\b|years old|vanus|aastane/i;
  const CLOSE = 'button,[role="button"],a,[class*="close" i],[aria-label*="close" i],[aria-label*="sulge" i]';
  const CLOSES = /^(×|✕|✖|x|close|sulge|no,? thanks|ei,? aitäh)$/i;

  function floating(el) {
    let found = null;
    for (let e = el; e && e !== document.body && e !== document.documentElement; e = e.parentElement)
      if (getComputedStyle(e).position === "fixed" || e.matches("dialog[open]")) found = e;
    return found;
  }

  // The window over the middle of the page, when the page behind it cannot be used.
  function popup() {
    const [x, y] = [innerWidth / 2, innerHeight / 2];
    const box = floating(document.elementFromPoint(x, y));
    return box && floating(document.elementFromPoint(4, y)) ? box : null;
  }

  function isOffer(box) {
    if (box.querySelector('input[type="password"]')) return false;
    if (box.querySelector(OFFER_FRAME)) return true;
    // `innerText` takes long when the box is a whole app.
    if (!OFFER.test(box.textContent)) return false;
    const text = box.innerText;
    if (text.length > 2000 || !OFFER.test(text) || AGE.test(text)) return false;
    // Some sites draw all of their page in a fixed box. That is no window over the page.
    return document.body.innerText.length > 2 * text.length;
  }

  function closeButton(box) {
    return [...box.querySelectorAll(CLOSE)].find((el) => {
      const text = el.innerText.trim();
      const leaves = el.tagName === "A" && !/^(#|javascript:|$)/.test(el.getAttribute("href") ?? "");
      const names = `${el.getAttribute("class")} ${el.id} ${el.getAttribute("aria-label")}`;
      const isCross = text.length < 3 && el.getBoundingClientRect().width <= 64 && /close|sulge/i.test(names);
      return !leaves && (isCross || CLOSES.test(text));
    });
  }

  const wanted = new WeakMap();
  const closed = new WeakSet();
  function closeOffer() {
    if (OFFER.test(location.pathname)) return;
    const box = popup();
    if (!box) return;
    // True for some seconds after a click, also after one in a frame.
    if (!wanted.has(box)) wanted.set(box, navigator.userActivation.isActive);
    if (wanted.get(box) || !isOffer(box)) return;
    // The site then knows that it is closed, and does not open it again.
    const button = !closed.has(box) && closeButton(box);
    closed.add(box);
    if (button) button.click();
    else {
      hide(box);
      unlockScroll();
      closeInside(box);
    }
  }
  setInterval(() => document.readyState === "complete" && whenIdle(closeOffer), 500);

  // Piano opens no other window while it thinks that this one is open. The frame needs some time to load.
  function closeInside(box) {
    let tries = 0;
    const timer = setInterval(() => {
      const frames = box.querySelectorAll(OFFER_FRAME);
      if (!box.isConnected || !frames.length || ++tries > 20) return clearInterval(timer);
      closeButton(box)?.click();
      for (const frame of frames) frame.contentWindow?.postMessage(CLOSE_OFFER, "*");
    }, 500);
  }
})();
