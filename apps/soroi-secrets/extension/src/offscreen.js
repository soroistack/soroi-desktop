// Chrome only: copies text for the service worker, which has no clipboard.
chrome.runtime.onMessage.addListener((message, _sender, reply) => {
  if (!message || message.target !== "offscreen" || message.type !== "copy") return;
  const area = document.createElement("textarea");
  area.value = message.text;
  document.body.append(area);
  area.select();
  const ok = document.execCommand("copy");
  area.remove();
  reply({ ok });
});
