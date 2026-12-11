// The per-screen locale files, read from disk. Used wherever the code runs in Node (tests, scripts). In a browser
// bundle the same list comes from files.vite.ts: package.json `imports` picks one by the "browser" condition.
import { readFileSync, readdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { LocaleFile } from "./catalogue.ts";

const LOCALES = fileURLToPath(new URL("../locales/", import.meta.url));

/** Every `*.json` in the `ss-*` folders of `root`, as `ss-client/terms.en.json` style paths, sorted. Dotfiles and other files are skipped. */
export function readLocaleFiles(root: string = LOCALES): LocaleFile[] {
  const files: LocaleFile[] = [];
  for (const folder of readdirSync(root, { withFileTypes: true })) {
    if (!folder.isDirectory() || !folder.name.startsWith("ss-")) continue;
    for (const name of readdirSync(`${root}/${folder.name}`).sort()) {
      if (name.startsWith(".") || !name.endsWith(".json")) continue;
      const json: unknown = JSON.parse(readFileSync(`${root}/${folder.name}/${name}`, "utf8"));
      files.push({ path: `${folder.name}/${name}`, json });
    }
  }
  return files;
}

export const localeFiles: LocaleFile[] = readLocaleFiles();
