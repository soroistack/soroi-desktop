import { ask } from "./app.js";
import { make, open } from "./page.js";

const list = document.getElementById("list");

function row({ id, name, description, enabled, icons, optionsUrl }) {
  const largest = icons?.at(-1)?.url;
  const toggle = make("input", { type: "checkbox", checked: enabled, ariaLabel: `Turn on ${name}` });
  toggle.addEventListener("change", () => chrome.management.setEnabled(id, toggle.checked).catch(show));
  const button = (text, action) => {
    const element = make("button", { textContent: text });
    element.addEventListener("click", action);
    return element;
  };
  const buttons = make("div", { className: "buttons" });
  if (optionsUrl && enabled) buttons.append(button("Options", () => open(optionsUrl)));
  buttons.append(
    button("Details", () => ask(`extension/${id}`)),
    button("Remove", () => chrome.management.uninstall(id, { showConfirmDialog: true }).catch(() => {})),
  );
  return make(
    "div",
    { className: "item" },
    largest ? make("img", { src: largest, alt: "" }) : make("span", { className: "blank" }),
    make("div", { className: "text" }, make("strong", { textContent: name }), make("p", { textContent: description })),
    buttons,
    toggle,
  );
}

async function show() {
  const all = await chrome.management.getAll();
  const own = all.filter((one) => one.type === "extension" && one.id !== chrome.runtime.id);
  own.sort((a, b) => a.name.localeCompare(b.name));
  list.replaceChildren(...own.map(row));
  if (!own.length) list.append(make("p", { className: "empty", textContent: "No extensions yet." }));
}

for (const event of ["onInstalled", "onUninstalled", "onEnabled", "onDisabled"]) chrome.management[event].addListener(show);
await show();
requestAnimationFrame(() => document.body.classList.remove("still"));
