# Browser extension ↔ Secrets app

The extension fills only when the person asks: the toolbar button, the keyboard shortcut or the context menu. It has no content scripts and no host permissions. It uses `activeTab` + `scripting` to read the page's form and fill it, after that gesture only.

The extension talks to the desktop app over native messaging. The host name is `dev.soroi.secrets`. The host is the `soroi-secrets` binary itself: Chrome starts it with the extension origin as the argument, Firefox with the host manifest path and the add-on id, and it relays each message to the running app (it starts the app when none runs). The picker is the app's own window, never a page overlay.

## Messages

Every message from the extension has an `id` (number, unique per port) and a `type`. The answer carries the same `id`. Each request gets one answer. A request may wait minutes while the person picks in the app window.

Errors: `{ "id": 1, "ok": false, "error": "text for the person", "cancelled": true? }`. `cancelled` means the person closed the window: show nothing.

### `status`

```json
{ "id": 1, "type": "status" }
→ { "id": 1, "ok": true, "app": "0.1.0", "locked": false }
```

### `fill`

```json
{
  "id": 2, "type": "fill",
  "origin": "https://github.com",
  "title": "Sign in to GitHub",
  "page": { "username": true, "password": true, "code": false },
  "itemId": null,
  "after": null
}
→ { "id": 2, "ok": true, "itemId": "0193…", "step": "username", "value": "kaarel", "more": true, "token": "…" }
```

- `origin` is `location.origin` of the tab's top frame. The app shows it in the picker and offers only items with a URL of exactly this origin (scheme, host and port).
- `page` says which fields the page shows now. When all three are false, the app treats every step as possible and the value goes into the focused field.
- `itemId` + `after` + `token`: the extension remembers, per tab and origin, the item picked last, the last step filled and the `token` from that answer (for 2 minutes, in `chrome.storage.session`). The next press sends them, so it fills the next step without the picker: username → password → code. Without `itemId` the app opens the picker. The token is single-use and bound to the item and origin, so another program on the computer cannot ask for the next step without the picker.
- `step` is `username`, `password` or `code` (the current TOTP code). `more` is true when the item has a later step.
- For the `code` step, when the page has no code field and no focused field, the extension copies the code to the clipboard (Chrome through an offscreen page) and shows ✓ on the toolbar button.
- The app skips steps the item lacks or the page does not show. When no step is left, it answers `ok: false` with `error: "Nothing left to fill"`, and the extension forgets the memory for that tab, so the next press opens the picker again.

### `save`

```json
{ "id": 3, "type": "save", "origin": "https://github.com", "title": "…", "username": "kaarel", "password": "…" }
→ { "id": 3, "ok": true, "itemId": "0193…" }
```

The extension reads the username and password the person typed into the page form. The app window shows them for the person to name the item or update an existing item for this origin. Nothing is saved without a click there.

### `generate`

```json
{ "id": 4, "type": "generate", "origin": "https://github.com", "title": "…", "username": "kaarel" }
→ { "id": 4, "ok": true, "itemId": "0193…", "step": "password", "value": "…", "more": false }
```

The app window lets the person pick length and character sets and a new or existing item. It saves the password first and then answers, so a failed fill never loses it. The extension fills every visible empty password field (new + confirm).

## Filling

- Set the value through the element's native `value` setter, then dispatch `input` and `change` events (bubbling), so React and Vue forms see it.
- Never submit, never press Enter, never click buttons.
- The top frame only.
