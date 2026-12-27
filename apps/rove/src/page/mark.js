// Puts a dot before the title of a tab that an AI app used.
(() => {
  if (window !== top) return;
  const DOT = "●";
  // A page that fights for its title wins.
  let left = 30;
  const mark = () => {
    // The page has not read its own title yet, and would add it to this one.
    if (!document.title && document.readyState === "loading") return;
    if (document.title.startsWith(DOT) || !left) return;
    left--;
    document.title = `${DOT} ` + (document.title || location.host);
  };
  mark();
  document.addEventListener("DOMContentLoaded", mark);
  new MutationObserver(mark).observe(document, { childList: true, subtree: true, characterData: true });
})();
