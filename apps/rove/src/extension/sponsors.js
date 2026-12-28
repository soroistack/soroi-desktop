// Skips parts of YouTube videos with the times that viewers sent to SponsorBlock.
(async () => {
  const choices = await chrome.runtime.sendMessage("choices");
  const PARTS = {
    sponsor: ["Sponsor", "#00d400"],
    selfpromo: ["Self-promotion", "#ffff00"],
    interaction: ["Reminder", "#cc00ff"],
    outro: ["End cards", "#0202ed"],
    intro: ["Intro", "#00ffff"],
    preview: ["Preview or recap", "#008fd6"],
    hook: ["Hook", "#395699"],
    filler: ["Filler", "#7300ff"],
    music_offtopic: ["Part without music", "#ff9900"],
    poi_highlight: ["Highlight", "#ff1684"],
    exclusive_access: ["Exclusive access", "#008a5c"],
    chapter: ["Chapter", "#000000"],
  };
  const wanted = Object.keys(PARTS).filter((part) => choices[part] !== "off");
  if (!wanted.length) return;

  const style = document.createElement("style");
  style.textContent = `
    .rove-parts { position: absolute; inset: 0; z-index: 36; overflow: hidden; pointer-events: none; }
    .rove-parts i { position: absolute; top: 0; height: 100%; min-width: 3px; opacity: .7; }
    .rove-notice { position: absolute; right: 16px; bottom: 88px; z-index: 60; display: flex; align-items: center; gap: 12px; height: 40px; padding: 0 6px 0 14px; border-radius: 8px; background: rgb(28 28 28 / .92); color: #fff; font: 500 14px Roboto, Arial, sans-serif; }
    .rove-notice button { height: 28px; padding: 0 12px; border: 0; border-radius: 6px; background: rgb(255 255 255 / .16); color: #fff; font: inherit; cursor: pointer; transition: background-color 150ms; }
    .rove-notice button:hover { background: rgb(255 255 255 / .28); }
    .rove-label { display: inline-block; margin-top: 6px; padding: 2px 8px; border-radius: 6px; color: #fff; font: 500 13px/20px Roboto, Arial, sans-serif; }
    .rove-chapter { overflow: hidden; max-width: 320px; margin-left: 12px; color: #fff; font-size: 13px; text-overflow: ellipsis; white-space: nowrap; }`;
  document.documentElement.append(style);

  const make = (tag, className, textContent = "") => Object.assign(document.createElement(tag), { className, textContent });

  let now = {};
  let timer;

  // In the small player the address is the one of the page behind it.
  const videoId = () =>
    new URLSearchParams(location.search).get("v") ??
    location.pathname.match(/^\/(?:shorts|embed)\/([\w-]{11})/)?.[1] ??
    document.querySelector("ytd-watch-flexy")?.getAttribute("video-id");

  async function load(id) {
    now.clear?.();
    const own = (now = { id, parts: [], undone: new Set(), clear });
    // The server gets four characters of the hash, which fit many videos.
    const hash = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(id));
    const start = [...new Uint8Array(hash, 0, 2)].map((byte) => byte.toString(16).padStart(2, "0")).join("");
    const query = new URLSearchParams({
      categories: JSON.stringify(wanted),
      actionTypes: JSON.stringify(["skip", "mute", "full", "poi", "chapter"]),
    });
    const answer = await fetch(`https://sponsor.ajay.app/api/skipSegments/${start}?${query}`).catch(() => {});
    if (!answer?.ok) return;
    const found = (await answer.json()).find(({ videoID }) => videoID === id);
    own.parts = (found?.segments ?? [])
      .map(({ UUID, category, actionType, segment: [from, to], description, videoDuration }) => ({
        id: UUID,
        category,
        type: actionType,
        from,
        to,
        name: description,
        length: videoDuration,
      }))
      .sort((a, b) => a.from - b.from);
  }

  function clear() {
    clearTimeout(timer);
    for (const element of [this.bar, this.notice, this.label, this.chapter]) element?.remove();
    if (this.muted) this.muted.muted = false;
  }

  function draw(player, video) {
    now.bar?.remove();
    now.drawn = video.duration;
    now.bar = make("div", "rove-parts");
    for (const { category, type, from, to } of now.parts) {
      if (type === "full") continue;
      const mark = make("i", "");
      const width = type === "poi" || type === "chapter" ? "3px" : `${((to - from) / video.duration) * 100}%`;
      Object.assign(mark.style, { left: `${(from / video.duration) * 100}%`, width, background: PARTS[category][1] });
      now.bar.append(mark);
    }
    player.querySelector(".ytp-progress-bar")?.append(now.bar);
  }

  function label() {
    const whole = now.parts.find(({ type }) => type === "full");
    const title = document.querySelector("ytd-watch-metadata h1");
    if (!whole || !title || now.label?.isConnected) return;
    now.label = make("span", "rove-label", PARTS[whole.category][0]);
    // White text needs a dark ground, and some of the colors are bright.
    now.label.style.background = `color-mix(in srgb, ${PARTS[whole.category][1]} 60%, #000)`;
    title.append(now.label);
  }

  function chapter(player, time) {
    const { name = "" } = now.parts.findLast(({ type, from, to }) => type === "chapter" && from <= time && time < to) ?? {};
    if (!name && !now.chapter) return;
    now.chapter ??= make("div", "rove-chapter");
    if (now.chapter.textContent !== name) now.chapter.textContent = name;
    if (!now.chapter.isConnected) player.querySelector(".ytp-time-display")?.after(now.chapter);
  }

  function notice(player, key, text, action, run) {
    if (now.notice?.isConnected && now.notice.dataset.key === key) return now.notice;
    now.notice?.remove();
    const element = make("div", "rove-notice", text);
    const button = make("button", "", action);
    button.addEventListener("click", (event) => {
      event.stopPropagation();
      element.remove();
      run();
    });
    element.dataset.key = key;
    element.append(button);
    player.append(element);
    return (now.notice = element);
  }

  const inside = (time) => now.parts.filter(({ id, from, to }) => from <= time && time < to - 0.2 && !now.undone.has(id));
  const automatic = (time) => inside(time).filter(({ type, category }) => type === "skip" && choices[category] === "skip");

  function skip(player, video, first) {
    const { currentTime } = video;
    const { undone } = now;
    const jumped = [];
    let to = currentTime;
    // The next part can start where this one ends.
    for (let part = first; part; part = automatic(to).find((one) => !jumped.includes(one))) {
      jumped.push(part);
      to = Math.min(part.to, video.duration);
    }
    video.currentTime = to;
    const shown = notice(player, first.id, `${PARTS[first.category][0]} skipped`, "Undo", () => {
      for (const { id } of jumped) undone.add(id);
      video.currentTime = currentTime;
    });
    setTimeout(() => shown.remove(), 4000);
  }

  function follow(video) {
    const player = video.closest("#movie_player, #shorts-player");
    if (!player || player.classList.contains("ad-showing") || !(video.duration > 0)) return;
    const id = videoId();
    if (!id) return;
    if (id !== now.id) return void load(id);
    // The times of a video that was cut again no longer fit.
    if (!now.checked && now.parts.length) {
      now.checked = true;
      now.parts = now.parts.filter(({ type, length }) => type === "full" || !length || Math.abs(length - video.duration) < 2);
    }
    if (!now.parts.length) return;
    if (now.drawn !== video.duration || !now.bar.isConnected) draw(player, video);
    label();

    const time = video.currentTime;
    chapter(player, time);

    const mute = inside(time).some(({ type, category }) => type === "mute" && choices[category] === "skip");
    if (mute && !video.muted) {
      video.muted = true;
      now.muted = video;
    } else if (!mute && now.muted) {
      now.muted.muted = false;
      now.muted = undefined;
    }

    const [part] = automatic(time);
    if (part) return skip(player, video, part);

    const highlight = now.parts.find(({ type, category }) => type === "poi" && choices[category] === "ask");
    const offered = inside(time).find(({ type, category }) => type === "skip" && choices[category] === "ask");
    if (offered)
      notice(player, offered.id, PARTS[offered.category][0], "Skip", () => (video.currentTime = Math.min(offered.to, video.duration)));
    else if (highlight && time < 10 && highlight.from > time)
      notice(player, highlight.id, PARTS.poi_highlight[0], "Skip to it", () => (video.currentTime = highlight.from));
    else if (now.parts.some(({ id, category }) => id === now.notice?.dataset.key && choices[category] === "ask")) now.notice.remove();

    // The browser reports the time only four times a second.
    clearTimeout(timer);
    const next = now.parts.find(({ type, category, from }) => type !== "full" && choices[category] === "skip" && from > time);
    const wait = ((next?.from - time) / video.playbackRate) * 1000;
    if (wait < 400 && !video.paused) timer = setTimeout(follow, wait + 5, video);
  }

  for (const event of ["timeupdate", "seeking", "playing", "durationchange"])
    document.addEventListener(event, ({ target }) => target instanceof HTMLVideoElement && follow(target), true);
})();
