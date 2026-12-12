# Soroi Secrets browser extension

The extension fills logins from the Soroi Secrets desktop app. It works in Chrome, Chromium, Brave and Firefox (128 or newer).

It does something only when you ask:

- Toolbar button or `Ctrl+Shift+L`: fill the next field.
- Right-click menu: "Fill with Secrets", "Generate password", "Save this login".

The picker is the Secrets app window. It shows the page origin and offers only items with exactly that origin. The extension never draws in the page and never submits a form.

Each press fills one step: username, then password, then code. When the page has no code field Secrets can find, the code is copied instead and the button shows ✓: paste it. The extension remembers the picked item per tab and origin for 2 minutes, so the next press fills the next step without the picker. "Generate password" fills every empty password field (new and repeat). "Save this login" sends the username and password you typed to the app, and the app asks you to save them.

Passkeys: right-click the toolbar button and turn on "Use Secrets for passkeys". The browser asks for access to all https sites, because a site's passkey request must reach Secrets before the page goes on. Then a passkey sign-up offers to save the passkey in Secrets, and a sign-in lists the passkeys Secrets has for the site. "Use another passkey app" in the Secrets window hands the request back to the browser (its own passkeys, a phone or a security key). Sites without a passkey in Secrets go straight to the browser.

Errors show as "!" on the toolbar button for a few seconds. Hover over the button to read the error.

The extension talks to the app over native messaging (host `dev.soroi.secrets`). See `PROTOCOL.md`.

## Build

```sh
./build.sh
```

This writes `dist/chrome/` and `dist/firefox/`. It needs only bash.

## Load in Chrome, Chromium or Brave

1. Open `chrome://extensions` (Brave: `brave://extensions`).
2. Turn on Developer mode.
3. Click "Load unpacked" and pick `dist/chrome`.
4. In the Secrets app, open Settings and set up the browser. This installs the native messaging host manifest.

The extension ID is fixed by the `key` in `manifest.chrome.json`:

```
cccodoadeljjojfgdmmmhmpoglmhblol
```

The native host manifest must allow `chrome-extension://cccodoadeljjojfgdmmmhmpoglmhblol/`.

## Load in Firefox

1. Open `about:debugging#/runtime/this-firefox`.
2. Click "Load Temporary Add-on" and pick `dist/firefox/manifest.json`.
3. In the Secrets app, open Settings and set up the browser.

The add-on ID is `secrets@soroi.dev`. The native host manifest must list it in `allowed_extensions`. A temporary add-on is removed when Firefox closes.

## Test

Use the local test page, never a real site:

```sh
python3 -m http.server 8765 --bind 127.0.0.1 --directory test
```

Open `http://127.0.0.1:8765/login.html`, or `github.html` for a GitHub-like sign in (username and password on one page, then the 2FA code; `github.html#plain` hides the code field, so the code is copied). The origin is `http://127.0.0.1:8765`, so give a test item that URL in the app. The page has a three-step sign in (username, password, code) and a sign-up form with a new and a repeat password. It logs the `input` and `change` events it gets.

Passkeys: test on https://webauthn.io with a made-up username (it is a test site; nothing there is a real account). Register, then Authenticate. Without network, `http://localhost` pages work too.

## Privacy

- No content scripts and no host permissions until you turn on passkeys. For filling it uses `activeTab`, so it can reach only the tab you acted on, and only until that tab goes to another page.
- With passkeys on, two small scripts run in every https page (`passkeys-page.js`, `passkeys-bridge.js`). They only forward `navigator.credentials.create` and `get` calls for passkeys, and read nothing else on the page. The passkey's private key stays in the Secrets app; the extension sees only the signed answer.
- It fills the top frame only.
- `clipboardWrite` (and `offscreen` in Chrome) is only for copying the 2FA code when a page has no code field.
- It sends the app only the page origin, the page title, and which fields the page shows. "Save this login" also sends the username and password in the form. "Generate password" also sends the username.
- It keeps no passwords. The 2-minute memory holds only the item ID and the last step, in session storage, which the browser clears when it closes.
