/// <reference types="vite/client" />
// The per-screen locale files, for a browser bundle (Vite). Node reads the same files from disk in files.node.ts.
// The glob is eager and literal: Vite replaces it at build time with the files in the ss-* folders.
import type { LocaleFile } from "./catalogue.ts";

const modules = import.meta.glob("../locales/ss-*/*.json", { eager: true, import: "default" });

export const localeFiles: LocaleFile[] = Object.entries(modules)
  .map(([key, json]) => ({ path: key.replace(/^.*\/locales\//, ""), json }))
  .sort((a, b) => (a.path < b.path ? -1 : 1));
