// Runs in each page before its own scripts. It draws the boxes on the changed parts, plays the steps of the
// change, and tells Twofold about scrolling. SETUP comes from `pages.rs`.
((SETUP) => {
  if (window.top !== window || window.__twofold) return;

  // Twofold reads these lines and keeps them out of the console.
  const log = console.debug.bind(console);
  const tell = (event) => log('twofold:' + JSON.stringify(event));

  // A change with its own storage starts clean, once for each time it opens.
  try {
    if (SETUP.storage && sessionStorage.getItem('twofold') !== SETUP.visit) {
      localStorage.clear();
      sessionStorage.clear();
      for (const [key, value] of Object.entries(SETUP.storage)) {
        const store = key.startsWith('session:') ? sessionStorage : localStorage;
        store.setItem(key.replace(/^session:/, ''), typeof value === 'string' ? value : JSON.stringify(value));
      }
      sessionStorage.setItem('twofold', SETUP.visit);
    }
  } catch {}

  let show = SETUP.show;
  // The page is drawn smaller than its layout, and the labels stay readable.
  let zoom = SETUP.zoom;
  let layer;
  let lastBoxes = '';
  let lastFound = '';
  let ready = false;
  let quietUntil = 0;
  // Until the person does something, the changed part stays in view while the page still grows.
  let touched = false;
  let readyAt = 0;
  for (const type of ['wheel', 'pointerdown', 'keydown']) {
    addEventListener(
      type,
      () => {
        if (!touched) quietUntil = 0;
        touched = true;
      },
      { capture: true, passive: true },
    );
  }

  // Back puts a page where it was. Each side shows its own place then, so nobody scrolls it.
  const cameBack = () => {
    touched = true;
    quietUntil = Date.now() + 1000;
  };
  const cameBy = performance.getEntriesByType('navigation')[0]?.type;
  if (cameBy === 'back_forward') cameBack();
  addEventListener('pageshow', (event) => event.persisted && cameBack());
  navigation.addEventListener('navigate', (event) => event.navigationType === 'traverse' && cameBack());

  // The steps go on in the next page when one of them opens it. A reload plays them again.
  let played = 0;
  const setPlayed = (count) => {
    played = count;
    try {
      sessionStorage.setItem('twofold-steps', `${SETUP.visit} ${count}`);
    } catch {}
  };
  const nextStep = () => {
    try {
      const [visit, count] = (sessionStorage.getItem('twofold-steps') ?? '').split(' ');
      if (visit === SETUP.visit) return Number(count);
    } catch {}
    return played;
  };
  if (cameBy === 'reload') setPlayed(0);

  // The person can watch the steps, so Twofold takes the spinner away when the page shows up.
  if (SETUP.steps.length) {
    new PerformanceObserver((list) => list.getEntriesByName('first-contentful-paint').length && tell({ painted: true })).observe({
      type: 'paint',
      buffered: true,
    });
  }

  const all = (css) => {
    try {
      return [...document.querySelectorAll(css)];
    } catch {
      return null;
    }
  };

  // The layer is as large as the page, so a scroll does not move the boxes.
  function draw() {
    if (!document.body || !ready) return;
    const boxes = [];
    const named = SETUP.boxes.some((b) => b.label);
    const found = SETUP.boxes.map(({ css, label }) => {
      const elements = all(css);
      if (!elements) return -1;
      elements.forEach((element, i) => {
        const r = element.getBoundingClientRect();
        if (!r.width && !r.height) return;
        const text = named ? (i === 0 && label) || '' : boxes.length ? '' : SETUP.title;
        boxes.push([r.left + scrollX, r.top + scrollY, r.width, r.height].map(Math.round).concat(text));
      });
      return elements.length;
    });
    if (!layer?.isConnected) {
      layer = document.createElement('div');
      layer.style.cssText = 'all:initial;position:absolute;left:0;top:0;width:0;height:0;pointer-events:none;user-select:none;z-index:2147483647';
      document.documentElement.append(layer);
      lastBoxes = '';
    }
    // Pages with a script that watches every change would start a loop here, so nothing is drawn twice.
    const next = JSON.stringify([show, zoom, boxes]);
    if (next !== lastBoxes) {
      lastBoxes = next;
      layer.replaceChildren(...(show ? boxes.map(box) : []));
    }
    if (!touched && Date.now() - readyAt < 5000) toFirst();
    if (found.join() !== lastFound) {
      lastFound = found.join();
      tell({ found });
    }
  }

  function box([x, y, w, h, text]) {
    const element = document.createElement('div');
    const left = Math.max(1, x - 4);
    const px = (n) => `${n / zoom}px`;
    element.style.cssText =
      `all:initial;pointer-events:none;position:absolute;left:${left}px;top:${y - 4}px;width:${w + x - left + 4}px;height:${h + 8}px;box-sizing:border-box;` +
      `border:${px(2)} solid ${SETUP.color};border-radius:6px;box-shadow:0 0 0 ${px(3)} ${SETUP.color}33;`;
    if (text) {
      const label = document.createElement('div');
      label.textContent = text;
      label.style.cssText =
        `all:initial;pointer-events:none;user-select:none;position:absolute;${(innerWidth + scrollX - x) * zoom < 260 ? 'right' : 'left'}:0;${y < 34 / zoom ? 'top' : 'bottom'}:calc(100% + ${px(6)});max-width:${px(360)};` +
        `padding:${px(3)} ${px(9)};border-radius:${px(6)};background:${SETUP.color};color:${SETUP.ink};font:600 ${px(12)}/${px(18)} Geist,system-ui,sans-serif;` +
        'white-space:nowrap;overflow:hidden;text-overflow:ellipsis;';
      element.append(label);
    }
    return element;
  }

  const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

  async function find(css, text, time) {
    const start = Date.now();
    for (;;) {
      const visible = (e) => e.getBoundingClientRect().width || e.getBoundingClientRect().height;
      const element = all(css)?.find((e) => visible(e) && (!text || e.textContent.includes(text)));
      if (element || Date.now() - start > time) return element;
      await sleep(100);
    }
  }

  /** False when there is no page to go back to. */
  function goBack() {
    const left = ['popstate', 'pagehide'].map((type) => new Promise((done) => addEventListener(type, () => done(true), { once: true })));
    history.back();
    return Promise.race([...left, sleep(10000)]);
  }

  async function play() {
    for (let at = nextStep(); at < SETUP.steps.length; at = nextStep()) {
      const step = SETUP.steps[at];
      if (step.back) {
        setPlayed(at + 1);
        if (!(await goBack())) return tell({ missing: 'page to go back to' });
        await sleep(300);
        continue;
      }
      const css = step.click || step.fill || step.blur || step.waitFor;
      const element = step.wait ? await sleep(step.wait) : await find(css, step.text, step.optional ? 2000 : 10000);
      // This page can sleep while the steps go on in another one, and wake up when a step goes back to it.
      if (nextStep() !== at) continue;
      setPlayed(at + 1);
      if (step.wait || (!element && step.optional)) continue;
      if (!element) return tell({ missing: css + (step.text ? ` "${step.text}"` : '') });
      if (step.click) element.click();
      if (step.fill) {
        element.focus();
        // React does not see a plain change of the value.
        Object.getOwnPropertyDescriptor(Object.getPrototypeOf(element), 'value').set.call(element, step.value ?? '');
        for (const type of ['input', 'change']) element.dispatchEvent(new Event(type, { bubbles: true }));
      }
      if (step.blur) {
        element.focus();
        element.blur();
      }
      if (!step.waitFor) await sleep(300);
    }
  }

  // Many apps scroll a part of the page and not the page itself.
  const range = (e) => e.scrollHeight - e.clientHeight;
  const scrolls = (e) => range(e) > 0 && (e === document.scrollingElement || /auto|scroll/.test(getComputedStyle(e).overflowY));
  function placeOf(element) {
    if (element === document.scrollingElement) return [0, 0, innerWidth, innerHeight];
    const r = element.getBoundingClientRect();
    return [r.left, r.top, r.right, r.bottom];
  }
  function overlap(a, b) {
    const area = ([left, top, right, bottom]) => Math.max(0, right - left) * Math.max(0, bottom - top);
    const shared = area([Math.max(a[0], b[0]), Math.max(a[1], b[1]), Math.min(a[2], b[2]), Math.min(a[3], b[3])]);
    return shared / (area(a) + area(b) - shared);
  }
  function partAtSamePlace(place) {
    let best;
    let most = 0.3;
    const top = document.elementFromPoint((place[0] + place[2]) / 2, (place[1] + place[3]) / 2);
    for (let e = top ?? document.scrollingElement; e; e = e.parentElement) {
      const same = scrolls(e) ? overlap(place, placeOf(e)) : 0;
      if (same > most) [best, most] = [e, same];
    }
    return best;
  }
  const scrollToOfTheBrowser = Element.prototype.scrollTo;
  let last = '';
  document.addEventListener(
    'scroll',
    (event) => {
      if (Date.now() < quietUntil) return;
      const element = event.target === document ? document.scrollingElement : event.target;
      if (!element || range(element) <= 0) return;
      const next = { at: element.scrollTop / range(element), place: placeOf(element) };
      if (JSON.stringify(next) !== last) tell({ scroll: next });
      last = JSON.stringify(next);
    },
    { capture: true, passive: true },
  );

  // The keys of Twofold work in a page too, unless the person types or the page uses the key itself.
  addEventListener('keydown', (event) => {
    const { key, repeat, ctrlKey, altKey, metaKey, shiftKey } = event;
    if (!/^[a-z]$/i.test(key) || repeat || ctrlKey || altKey || metaKey || shiftKey) return;
    const target = event.composedPath()[0];
    if (target.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName)) return;
    // The page can still take the key after this.
    setTimeout(() => event.defaultPrevented || tell({ key: key.toUpperCase() }));
  });

  function toFirst() {
    for (const { css } of SETUP.boxes) {
      const element = all(css)?.[0];
      if (!element) continue;
      const r = element.getBoundingClientRect();
      const visible = r.width && r.top >= 0 && r.bottom <= innerHeight;
      quietUntil = Date.now() + 500;
      element.scrollIntoView({ block: visible ? 'nearest' : 'center', inline: 'nearest', behavior: 'instant' });
      return;
    }
  }

  window.__twofold = {
    show(on) {
      show = on;
      draw();
    },
    zoom(to) {
      zoom = to;
      draw();
    },
    scroll(at, place) {
      const element = partAtSamePlace(place);
      if (!element) return;
      touched = true;
      last = '';
      quietUntil = Date.now() + 200;
      scrollToOfTheBrowser.call(element, { top: at * range(element), behavior: 'instant' });
    },
  };

  const loaded = () => new Promise((done) => (document.readyState === 'complete' ? done() : addEventListener('load', done, { once: true })));

  async function start() {
    if (SETUP.loggedOut && new RegExp(SETUP.loggedOut).test(location.pathname) && location.pathname !== SETUP.path) {
      tell({ loggedOut: true });
    }
    // A click on a page that is not ready yet does nothing, so the steps wait.
    if (nextStep() < SETUP.steps.length) {
      await loaded();
      await sleep(1000);
      await play();
    }
    ready = true;
    readyAt = Date.now();
    draw();
    tell({ ready: true });
    setInterval(draw, 400);
    addEventListener('resize', draw);
  }


  document.readyState === 'loading' ? document.addEventListener('DOMContentLoaded', start) : start();
})(/*SETUP*/);
