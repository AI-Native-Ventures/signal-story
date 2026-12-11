/// <reference types="vite/client" />
// The client portal's locale files only: ss-client. Picked by the resolve condition "ss-client" (package.json
// `imports`, set in portals/client/vite.config.ts), so no ss-admin string is in a portal bundle.
import type { LocaleFile } from "./catalogue.ts";
import { fromGlob } from "./files.glob.ts";

export const localeFiles: LocaleFile[] = fromGlob(
  import.meta.glob("../locales/ss-client/*.json", { eager: true, import: "default" }),
);
