// The strings the library components read: locales/en.json (both surfaces) plus locales/ss-admin/library.en.json (the
// keys of components only the admin portal draws, merged into the same groups). The tests check every t("key") of
// packages/ui/src against this, the same catalogue t() builds.
import { readFileSync } from "node:fs";
import path from "node:path";

const locales = path.resolve(import.meta.dirname, "..", "..", "i18n", "locales");
const load = (...parts) => JSON.parse(readFileSync(path.join(locales, ...parts), "utf8"));

function merge(target, source, trail = "") {
  for (const [key, value] of Object.entries(source)) {
    const here = trail === "" ? key : `${trail}.${key}`;
    if (!Object.hasOwn(target, key)) target[key] = value;
    else if (typeof target[key] === "object" && typeof value === "object") merge(target[key], value, here);
    else throw new Error(`${here} is in en.json and in ss-admin/library.en.json`);
  }
  return target;
}

export const en = merge(load("en.json"), load("ss-admin", "library.en.json"));
