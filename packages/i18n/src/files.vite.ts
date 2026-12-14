/// <reference types="vite/client" />
// Every per-screen locale file, for a browser build that names no surface (the component gallery). A portal or the
// desktop names its surface with a resolve condition and gets files.client.ts or files.admin.ts instead, so its bundle
// holds only its own strings. Node reads the same files from disk in files.node.ts.
// The glob is eager and literal: Vite replaces it at build time with the files in the ss-* folders.
import type { LocaleFile } from "./catalogue.ts";
import { fromGlob } from "./files.glob.ts";

export const localeFiles: LocaleFile[] = fromGlob(
  import.meta.glob("../locales/ss-*/*.json", { eager: true, import: "default" }),
);
