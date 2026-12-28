// A website must not show these pages in a frame of its own and trick the person into a click.
const parents = [...location.ancestorOrigins];
if (parents.length !== 1 || !parents[0].startsWith("rove://")) {
  document.documentElement.remove();
  throw new Error("This page works only inside Rove.");
}

export function make(tag, properties = {}, ...children) {
  const element = Object.assign(document.createElement(tag), properties);
  element.append(...children);
  return element;
}

export const icon = (url) => make("img", { alt: "", src: chrome.runtime.getURL(`_favicon/?pageUrl=${encodeURIComponent(url)}&size=32`) });

// The pages of Rove open in the same tab.
export const open = (url) => (url.startsWith("rove://") ? chrome.tabs.update({ url }) : chrome.tabs.create({ url }));

for (const button of document.querySelectorAll("[data-open]")) button.addEventListener("click", () => open(button.dataset.open));
