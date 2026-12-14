// Turns a Vite glob result into the sorted LocaleFile list. Shared by files.vite.ts, files.client.ts and files.admin.ts.
import type { LocaleFile } from "./catalogue.ts";

export function fromGlob(modules: Record<string, unknown>): LocaleFile[] {
  return Object.entries(modules)
    .map(([key, json]) => ({ path: key.replace(/^.*\/locales\//, ""), json }))
    .sort((a, b) => (a.path < b.path ? -1 : 1));
}
