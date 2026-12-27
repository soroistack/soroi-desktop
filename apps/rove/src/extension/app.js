// The way to the browser itself. Only this extension knows the token.
const TOKEN = "APP_TOKEN";

export async function ask(path) {
  const answer = await fetch(`https://rove.internal/${path}`, { headers: { "x-token": TOKEN } });
  return answer.json();
}

export const choices = () => chrome.storage.local.get({ block_ads: true });
