// Hides the parts of Chromium's own settings that Rove has turned off or has a page for.
const sheet = new CSSStyleSheet();
sheet.replaceSync(`#people, #autofill, #ai, #search, #defaultBrowser, #about-menu, #privacyGuideLinkRow, #extensionsLink, #product-logo, #privacyGuidePromo,
  settings-people-page-index, settings-autofill-page-index, settings-ai-page-index, settings-safety-hub-entry-point
  { display: none !important }`);
const attach = Element.prototype.attachShadow;
Element.prototype.attachShadow = function (options) {
  const root = attach.call(this, options);
  // The element sets its own styles right after this call.
  Promise.resolve().then(() => root.adoptedStyleSheets.push(sheet));
  return root;
};
