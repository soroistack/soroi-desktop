// The app sends this event when an AI app uses the page for the first time. The app then says which tabs it means.
document.addEventListener("ROVE_SIGNAL-ai", () => chrome.runtime.sendMessage("ai"));
