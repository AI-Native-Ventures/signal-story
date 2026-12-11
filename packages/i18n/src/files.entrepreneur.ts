/// <reference types="vite/client" />
// The entrepreneur portal's locale files only: ss-entrepreneur. Picked by the resolve condition "ss-entrepreneur"
// (package.json `imports`, set in portals/entrepreneur/vite.config.ts), so no ss-admin or ss-client string is in the
// portal bundle.
import type { LocaleFile } from "./catalogue.ts";
import { fromGlob } from "./files.glob.ts";

export const localeFiles: LocaleFile[] = fromGlob(
  import.meta.glob("../locales/ss-entrepreneur/*.json", { eager: true, import: "default" }),
);
