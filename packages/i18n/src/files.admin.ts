/// <reference types="vite/client" />
// The desktop's locale files only: ss-admin. Picked by the resolve condition "ss-admin" (package.json `imports`, set in
// the desktop Vite configs), so no ss-client string is in a desktop bundle.
import type { LocaleFile } from "./catalogue.ts";
import { fromGlob } from "./files.glob.ts";

export const localeFiles: LocaleFile[] = fromGlob(
  import.meta.glob("../locales/ss-admin/*.json", { eager: true, import: "default" }),
);
