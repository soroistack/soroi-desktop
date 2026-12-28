// Compares the keys on the app pages with the keys each app's settings.rs (or Tether's config.rs) reads.
// Run: node scripts/check-settings.ts
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { APP_SETTINGS } from "../src/features/landing/settings.ts";

const apps = join(import.meta.dirname, "..", "..", "apps");
// A match arm that sets a setting: `"sort" => s.sort = ...`, `"output" | "outputs" => {`.
const ARM = /^\s*("[a-z_]+"(?:\s*\|\s*"[a-z_]+")*)\s*(?:if [^=]*)?=>\s*(?:s\.|self\.|\{)/;
// Apps with one key compare it directly: `if k.trim() == "theme" {`.
const ONE_KEY = /k\.trim\(\) == ("[a-z_]+")/;
// Tether's config.rs sets fields on `c` and a few locals: `"kitty_mod" => kitty_mod = ...`.
const CONFIG_ARM = /^\s*("[a-z_]+"(?:\s*\|\s*"[a-z_]+")*)\s*=>\s*(?:c\.|\{|[a-z_]+ = )/;

let failed = false;
for (const [id, settings] of Object.entries(APP_SETTINGS)) {
  const source = [
    join(apps, id, "src/settings.rs"),
    join(apps, `soroi-${id}`, "src/settings.rs"),
    join(apps, id, "src/config.rs"),
  ].find(existsSync);
  if (!source) {
    if (settings.file) {
      console.error(`${id}: the page names ${settings.file}, but the app has no settings.rs`);
      failed = true;
    }
    continue;
  }
  const arms = readFileSync(source, "utf8")
    .split("\n")
    .map((line) => (source.endsWith("config.rs") ? CONFIG_ARM : ARM).exec(line)?.[1] ?? ONE_KEY.exec(line)?.[1])
    .filter((arm) => arm !== undefined)
    .map((arm) => [...arm.matchAll(/"([a-z_]+)"/g)].map((m) => m[1] ?? ""));
  const onPage = new Set((settings.keys ?? []).map((k) => k.key).filter((k) => !k.includes("<")));
  for (const names of arms) {
    if (!names.some((n) => onPage.has(n))) {
      console.error(`${id}: settings.rs reads "${names.join('" | "')}", the page does not list it`);
      failed = true;
    }
  }
  const read = new Set(arms.flat());
  for (const key of onPage) {
    if (!read.has(key)) {
      console.error(`${id}: the page lists "${key}", settings.rs does not read it`);
      failed = true;
    }
  }
}
if (failed) process.exit(1);
console.log(`Settings keys match for ${Object.keys(APP_SETTINGS).length} apps.`);
