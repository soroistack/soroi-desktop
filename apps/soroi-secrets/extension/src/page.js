// Runs in the page through chrome.scripting.executeScript. The browser sends
// only the function source, so it must not use anything from outside its body.
export function secretsPage(action, arg) {
  const textTypes = ["text", "email", "tel"];
  const nonText = ["checkbox", "radio", "button", "submit", "reset", "hidden", "file", "image", "range", "color"];

  const isVisible = (el) => {
    if (el.disabled || el.readOnly || el.type === "hidden") return false;
    const rect = el.getBoundingClientRect();
    if (rect.width === 0 || rect.height === 0) return false;
    const style = getComputedStyle(el);
    return style.visibility !== "hidden" && style.display !== "none";
  };
  const tokens = (el) => (el.getAttribute("autocomplete") || "").toLowerCase().split(/\s+/);
  const names = (el) => `${el.name} ${el.id}`;
  const precedes = (a, b) => Boolean(a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING);

  const inputs = [...document.querySelectorAll("input")].filter(isVisible);
  const passwords = inputs.filter((el) => el.type === "password");
  const textual = inputs.filter((el) => textTypes.includes(el.type));

  const isCode = (el) => {
    if (tokens(el).includes("one-time-code")) return true;
    if (/otp|totp|code|2fa|mfa/i.test(names(el)) && !/zip|postal|post_?code|country|promo|coupon|voucher/i.test(names(el))) return true;
    const max = el.maxLength;
    return el.getAttribute("inputmode") === "numeric" && max > 0 && max <= 8;
  };
  const codes = inputs.filter((el) => (textTypes.includes(el.type) || el.type === "number") && isCode(el));

  const findUsername = () =>
    textual.find((el) => tokens(el).some((t) => t === "username" || t === "email")) ||
    textual.find((el) => el.type === "email") ||
    textual.find((el) => /user|email|login/i.test(names(el)) && !isCode(el)) ||
    (passwords[0] ? textual.filter((el) => precedes(el, passwords[0])).pop() : undefined);

  const focusedEditable = () => {
    const el = document.activeElement;
    if (!el || el.disabled || el.readOnly) return null;
    if (el.tagName === "TEXTAREA") return el;
    if (el.tagName === "INPUT" && !nonText.includes(el.type)) return el;
    return null;
  };

  const setValue = (el, value) => {
    el.focus();
    const proto = el.tagName === "TEXTAREA" ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(proto, "value").set.call(el, value);
    el.dispatchEvent(new Event("input", { bubbles: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  };

  const noField = { ok: false, error: "No field to fill. Click into the field and try again." };

  if (action === "scan") {
    const username = findUsername();
    return {
      ok: true,
      origin: location.origin,
      title: document.title.slice(0, 200),
      page: { username: Boolean(username), password: passwords.length > 0, code: codes.length > 0 },
      username: username ? username.value : "",
    };
  }

  // The picker can stay open for minutes. The tab may show another site by then.
  if (location.origin !== arg.origin) return { ok: false, error: "The page changed. Press again to fill." };

  if (action === "fill") {
    const { step, value } = arg;
    if (step === "code") {
      const boxes = codes.slice(0, value.length);
      if (value.length > 1 && boxes.length === value.length && boxes.every((el) => el.maxLength === 1)) {
        boxes.forEach((el, i) => setValue(el, value[i]));
        return { ok: true };
      }
    }
    let target;
    if (step === "username") target = findUsername();
    else if (step === "password") target = passwords.find((el) => tokens(el).includes("current-password")) || passwords[0];
    else if (step === "code") target = codes[0];
    target = target || focusedEditable();
    // No code field: the extension copies the code instead, so the person can paste it.
    if (!target && step === "code") return { ok: true, copy: true };
    if (!target) return noField;
    setValue(target, value);
    return { ok: true };
  }

  if (action === "newPassword") {
    let targets = passwords.filter((el) => el.value === "");
    if (targets.length === 0) {
      const focused = focusedEditable();
      targets = focused ? [focused] : [];
    }
    if (targets.length === 0) return noField;
    targets.forEach((el) => setValue(el, arg.value));
    return { ok: true };
  }

  if (action === "read") {
    const filled = passwords.filter((el) => el.value !== "");
    const password = filled.find((el) => tokens(el).includes("new-password")) || filled[filled.length - 1];
    if (!password) return { ok: false, error: "Type the password in the page first." };
    const username = findUsername();
    return { ok: true, username: username ? username.value : "", password: password.value };
  }

  return { ok: false, error: `Unknown action ${action}` };
}
