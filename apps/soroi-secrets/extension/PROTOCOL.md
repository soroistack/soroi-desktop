# Browser extension ↔ Secrets app

The extension fills only when the person asks: the toolbar button, the keyboard shortcut or the context menu. It uses `activeTab` + `scripting` to read the page's form and fill it, after that gesture only.

Passkeys are the one exception, and they are off until the person turns them on (see Passkeys).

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

### `passkeyCreate`

A site called `navigator.credentials.create` for a passkey.

```json
{
  "id": 5, "type": "passkeyCreate", "requestId": "Zk3…",
  "origin": "https://webauthn.io", "rpId": "webauthn.io", "rpName": "WebAuthn.io",
  "user": { "id": "<b64url user handle>", "name": "kaarel", "displayName": "Kaarel" },
  "algorithms": [-8, -7, -257], "exclude": ["<b64url credential id>"],
  "clientDataHash": "<b64url SHA-256 of clientDataJSON>"
}
→ { "id": 5, "ok": true, "itemId": "0193…", "credentialId": "…", "attestationObject": "…",
    "authenticatorData": "…", "publicKey": "<b64url SPKI>", "publicKeyAlgorithm": -7, "transports": ["hybrid", "internal"] }
```

The app window shows the origin and the account, and saves the passkey in a new login item or an existing one for the site. It saves before it answers. Answers without a window:

- `{ "ok": false, "fallback": true }`: the site does not take ES256 (`-7`). The page asks the browser instead.
- `{ "ok": false, "excluded": true }`: a passkey in `exclude` is already in Secrets. The page gets `InvalidStateError`.
- `ok: false` with an error when `rpId` is not the page's host or a parent domain of it, or the page is not https (`http://localhost` is allowed).

### `passkeyGet`

A site called `navigator.credentials.get` for a passkey.

```json
{ "id": 6, "type": "passkeyGet", "requestId": "Zk4…", "origin": "https://webauthn.io", "rpId": "webauthn.io",
  "allow": [], "clientDataHash": "…" }
→ { "id": 6, "ok": true, "credentialId": "…", "authenticatorData": "…", "signature": "<b64url DER>", "userHandle": "…" }
```

The window lists the passkeys for `rpId` (only those in `allow` when it is not empty) from items not in trash. The person picks one; the app signs. With no matching passkey the app answers `fallback` at once, so sites with security keys or phone passkeys work as before.

In the window, "Use another passkey app" answers `fallback`. Cancel answers `cancelled` and the page gets `NotAllowedError`.

### `passkeyCancel`

```json
{ "id": 7, "type": "passkeyCancel", "requestId": "Zk4…" } → { "id": 7, "ok": true }
```

The page aborted the request (its `AbortSignal`). The app closes that window.

## Passkeys

- The toolbar button's right-click menu has "Use Secrets for passkeys". Turning it on asks the browser for the optional host permission (`https://*/*`, `http://localhost/*`) and registers two content scripts. Turning it off removes both.
- `passkeys-page.js` runs in the page's main world at `document_start`, top frame only. It replaces `navigator.credentials.create` and `get` for `publicKey` requests and reports `isUserVerifyingPlatformAuthenticatorAvailable` as true. It reads nothing else on the page. Conditional requests (`mediation: "conditional"`, the autofill list) go to the browser.
- `passkeys-bridge.js` runs in the extension's world. It passes requests to the background and answers back with `window.postMessage`. A page that sends its own request gets nothing it could not get by calling WebAuthn itself.
- The background takes the origin from the tab (`sender.url`), never from the page. It builds `clientDataJSON` (`type`, `challenge`, `origin`, `crossOrigin: false`) and sends only its hash to the app. The page gets `clientDataJSON` back with the answer.
- When the app is missing, closed or answers `fallback`, the page script calls the browser's own `create` or `get`.

## Filling

- Set the value through the element's native `value` setter, then dispatch `input` and `change` events (bubbling), so React and Vue forms see it.
- Never submit, never press Enter, never click buttons.
- The top frame only.
