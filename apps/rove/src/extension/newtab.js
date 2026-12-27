const list = document.getElementById("sites");

// Without the pages of Rove, and without the store that Chromium puts here before the person was there.
const isSite = ({ url }) => /^https?:/.test(url) && !url.startsWith("https://chrome.google.com/");
const sites = (await chrome.topSites.get()).filter(isSite);

for (const { url, title } of sites.slice(0, 8)) {
  const link = document.createElement("a");
  link.href = url;
  const icon = new Image();
  icon.src = chrome.runtime.getURL(`_favicon/?pageUrl=${encodeURIComponent(url)}&size=32`);
  icon.alt = "";
  const name = document.createElement("span");
  name.textContent = title || url;
  const host = document.createElement("small");
  host.textContent = new URL(url).host.replace(/^www\./, "");
  link.append(icon, name, host);
  list.append(link);
}

