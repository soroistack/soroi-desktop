// Plays YouTube videos without ads. No list can do this, because the ads come in the same answer as the video.
(() => {
  const ADS = ["adPlacements", "adSlots", "playerAds"];
  // The answer to a request with this has no ads. Without it, YouTube holds the video back for as long as the ads take.
  const NO_ADS = atob("eAFgAQ");
  // These options are fields in a row, so one more can follow the ones of a playlist.
  const withNoAds = (options = "") => {
    const old = atob(decodeURIComponent(options).replaceAll("-", "+").replaceAll("_", "/"));
    return encodeURIComponent(btoa(old.replace(NO_ADS, "") + NO_ADS).replaceAll("+", "-").replaceAll("/", "_"));
  };

  function clean(data) {
    for (const one of Array.isArray(data) ? data : [data]) {
      for (const answer of [one, one?.playerResponse]) {
        const id = answer?.videoDetails?.videoId;
        // YouTube also reads made-up answers with ads, to see if they go missing. Their IDs are too short.
        if (id?.length !== 11 || !ADS.some((name) => name in answer)) continue;
        for (const name of ADS) delete answer[name];
        askAgain(id, answer.playerConfig?.playbackStartConfig?.startSeconds);
      }
      if (Array.isArray(one?.entries))
        one.entries = one.entries.filter((entry) => !entry?.command?.reelWatchEndpoint?.adClientParams?.isAd);
    }
    return data;
  }

  // Only once for a video, also when the new answer has ads too.
  let asked;
  function askAgain(id, start) {
    if (id === asked || location.pathname !== "/watch") return;
    asked = id;
    let tries = 500;
    (function wait() {
      if (id !== asked) return;
      // YouTube does not play in a tab that nobody has looked at.
      if (document.hidden) return document.addEventListener("visibilitychange", wait, { once: true });
      const player = document.querySelector("#movie_player");
      if (player?.getPlayerResponse?.()?.videoDetails?.videoId === id) player.loadVideoById(id, start);
      else if (tries--) setTimeout(wait, 20);
    })();
  }

  let first;
  Object.defineProperty(window, "ytInitialPlayerResponse", { get: () => first, set: (answer) => (first = clean(answer)) });

  JSON.parse = new Proxy(JSON.parse, { apply: (parse, self, args) => clean(Reflect.apply(parse, self, args)) });
  Response.prototype.json = new Proxy(Response.prototype.json, {
    apply: (json, self, args) => Reflect.apply(json, self, args).then(clean),
  });
  JSON.stringify = new Proxy(JSON.stringify, {
    apply(stringify, self, args) {
      const request = args[0]?.playerRequest ?? args[0];
      const about = request?.playbackContext?.contentPlaybackContext;
      // Shorts have their ads between the videos.
      if (about && !about.currentUrl?.startsWith("/shorts/")) request.params = withNoAds(request.params);
      return Reflect.apply(stringify, self, args);
    },
  });
})();
