// Replaces titles and thumbnails on YouTube with the ones that viewers sent to DeArrow.
(async () => {
  const { new_titles, title_letters, new_thumbnails, other_thumbnails } = await chrome.runtime.sendMessage("choices");
  const WAIT = 2000;

  const videos = new Map();
  function lookUp(id) {
    if (!videos.has(id)) videos.set(id, Promise.race([download(id), new Promise((done) => setTimeout(done, WAIT))]).catch(() => {}));
    return videos.get(id);
  }
  async function download(id) {
    // The server gets four characters of the hash, which fit many videos.
    const hash = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(id));
    const start = [...new Uint8Array(hash, 0, 2)].map((byte) => byte.toString(16).padStart(2, "0")).join("");
    const answer = await fetch(`https://sponsor.ajay.app/api/branding/${start}`);
    const { titles, thumbnails, randomTime } = (await answer.json())[id] ?? {};
    const best = ([first] = []) => (first?.locked || first?.votes >= 0 ? first : undefined);
    return { title: best(titles), thumbnail: best(thumbnails), randomTime };
  }

  const SMALL = new Set("a an and as at but by for from in into nor of on or per the to via vs with".split(" "));
  const EMOJI = /(?![©®™])\p{Extended_Pictographic}|\p{Emoji_Modifier}|\u{200d}|\u{fe0f}/gu;
  function format(title) {
    if (title_letters === "same") return title.replace(/(^|\s)>(?=\S)/g, "$1");
    const words = title.replace(EMOJI, "").trim().split(/\s+/);
    const loud = (word) => /\p{Lu}.*\p{Lu}/u.test(word) && !/\p{Ll}|\d/u.test(word);
    const long = words.filter((word) => /\p{L}{2}/u.test(word));
    const shouting = long.filter(loud).length > long.length / 2;
    return words
      .map((word, at) => {
        // Viewers put this sign before a word that must stay as it is.
        if (/^>\S/.test(word)) return word.slice(1);
        // A short word in capitals is a name like NASA. A long one is a shout.
        const calm = loud(word) && (shouting || word.replace(/\P{L}/gu, "").length > 5) ? word.toLowerCase() : word;
        if (title_letters === "calm" && calm === word) return word;
        const inner = at > 0 && at < words.length - 1 && !/[:.!?|–—-]$/.test(words[at - 1]);
        if (inner && SMALL.has(calm.toLowerCase())) return calm.toLowerCase();
        // A name like iPhone has its capital later.
        return /\p{Lu}/u.test(calm) ? calm : calm.replace(/\p{L}/u, (letter) => letter.toUpperCase());
      })
      .join(" ");
  }

  // The link of a playlist or a mix also has the first video in it, but its title is not the one of the video.
  function linkedVideo(link) {
    const url = URL.parse(link?.href ?? "");
    const query = url?.searchParams;
    if (query?.has("start_radio") || (query?.has("list") && !query.has("index"))) return;
    return query?.get("v") ?? url?.pathname.match(/^\/shorts\/([\w-]{11})/)?.[1];
  }
  const openVideo = () =>
    new URLSearchParams(location.search).get("v") ?? location.pathname.match(/^\/(?:shorts|embed)\/([\w-]{11})/)?.[1];

  const TITLES = [
    ".ytLockupMetadataViewModelTitle .ytAttributedStringHost",
    ".shortsLockupViewModelHostMetadataTitle .ytAttributedStringHost",
    "a#video-title yt-formatted-string",
    "a#video-title:not(:has(yt-formatted-string))",
    "a #video-title",
  ].join();
  const OPEN_TITLES = "ytd-watch-metadata h1 yt-formatted-string, #movie_player:not(.ad-showing) .ytp-title-link";

  // What was done with each title and picture, and for which video.
  const done = new WeakMap();
  const textNodes = (element) => {
    const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
    const nodes = [];
    while (walker.nextNode()) nodes.push(walker.currentNode);
    return nodes;
  };

  async function changeTitle(element, id) {
    const text = element.textContent;
    const last = done.get(element);
    if (!id || !text.trim() || (last?.id === id && last.shown === text)) return;
    const original = last?.shown === text ? last.original : text;
    const own = { id, original, shown: text };
    done.set(element, own);
    element.style.visibility = "hidden";
    const video = await lookUp(id);
    // YouTube uses the same element for another video later.
    if (done.get(element) !== own) return;
    element.style.visibility = "";
    if (element.textContent !== text) return scan();
    own.shown = format(video?.title && !video.title.original ? video.title.title : original);
    // YouTube keeps its own text nodes, so they stay and only their text changes.
    textNodes(element).forEach((node, at) => (node.data = at ? "" : own.shown));
    for (const image of element.querySelectorAll("img")) image.style.display = "none";
    if (element.matches("h1 *")) tabTitle = own;
    scan();
  }

  let tabTitle;
  function changeTabTitle() {
    if (!tabTitle || tabTitle.id !== openVideo()) return;
    const wanted = document.title.replace(tabTitle.original.trim(), () => tabTitle.shown);
    if (wanted !== document.title) document.title = wanted;
  }

  // YouTube answers with a grey picture of 120 pixels when it does not have one.
  const loads = (url) =>
    new Promise((answer) => {
      const image = new Image();
      image.onload = () => answer(image.naturalWidth > 120);
      image.onerror = () => answer(false);
      image.src = url;
    });

  async function findPicture(id, short) {
    const { thumbnail, randomTime = 0.5 } = (await lookUp(id)) ?? {};
    if (thumbnail?.original) return;
    // YouTube has three frames of every video.
    const frame = 1 + Math.floor(randomTime * 3);
    const large = `https://i.ytimg.com/vi/${id}/${short ? "oar2" : `hq720_${frame}`}.jpg`;
    const urls = [large, `https://i.ytimg.com/vi/${id}/hq${frame}.jpg`];
    if (thumbnail) {
      const query = new URLSearchParams({ videoID: id, time: thumbnail.timestamp, redirectUrl: large });
      urls.unshift(`https://dearrow-thumb.ajay.app/api/v1/getThumbnail?${query}`);
    } else if (short || other_thumbnails === "original") return;
    for (const url of urls) if (await loads(url)) return url;
  }

  const pictures = new Map();
  async function changePicture(image, link) {
    const id = linkedVideo(link);
    const { src } = image;
    const last = done.get(image);
    if (last?.src === src && last.id === id) return;
    const own = { id, src };
    done.set(image, own);
    image.style.content = "";
    image.style.visibility = "";
    // A live stream has no frames yet.
    if (!id || !src.includes(`/${id}/`) || src.includes("_live")) return;
    image.style.visibility = "hidden";
    setTimeout(() => done.get(image) === own && (image.style.visibility = ""), WAIT);
    if (!pictures.has(id)) pictures.set(id, findPicture(id, link.pathname.startsWith("/shorts/")));
    const url = await pictures.get(id);
    if (done.get(image) !== own) return;
    if (url) image.style.content = `url("${url}")`;
    image.style.visibility = "";
  }

  function scan() {
    if (new_titles) {
      for (const element of document.querySelectorAll(TITLES)) changeTitle(element, linkedVideo(element.closest("a")));
      for (const element of document.querySelectorAll(OPEN_TITLES)) changeTitle(element, openVideo());
      changeTabTitle();
    }
    if (new_thumbnails)
      for (const image of document.querySelectorAll('a img[src*="ytimg.com/vi"]')) changePicture(image, image.closest("a"));
  }

  new MutationObserver(scan).observe(document, {
    subtree: true,
    childList: true,
    characterData: true,
    attributes: true,
    attributeFilter: ["src", "href"],
  });
  scan();
})();
