// The way to the browser itself. Only this extension knows the token.
const TOKEN = "APP_TOKEN";

export async function ask(path) {
  const answer = await fetch(`https://rove.internal/${path}`, { headers: { "x-token": TOKEN } });
  return answer.json();
}

export const choices = () =>
  chrome.storage.local.get({
    block_ads: true,
    skip_parts: true,
    sponsor: "skip",
    selfpromo: "skip",
    interaction: "skip",
    outro: "skip",
    intro: "off",
    preview: "off",
    hook: "off",
    filler: "off",
    music_offtopic: "off",
    poi_highlight: "ask",
    exclusive_access: "show",
    chapter: "show",
    new_titles: true,
    title_letters: "title",
    new_thumbnails: true,
    other_thumbnails: "frame",
  });
