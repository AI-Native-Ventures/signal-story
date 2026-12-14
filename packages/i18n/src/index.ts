// Every UI string goes through t(key). English only for now; French arrives later as another file
// in ../locales with the same keys.
//
// The catalogue is locales/en.json (the library's own strings) plus one file per screen: locales/ss-client/<file>.en.json under client.<file>,
// locales/ss-entrepreneur/<file>.en.json under entrepreneur.<file> and locales/ss-admin/<file>.en.json under admin.<file>. A screen task adds one new file and never edits a shared JSON.
// catalogue.ts holds the rules (strict: a duplicate prefix or a bad file fails at load time). `#locale-files` is the
// list of those files: read from disk in Node (files.node.ts), globbed by Vite in a browser (files.vite.ts).
import { localeFiles } from "#locale-files";
import en from "../locales/en.json" with { type: "json" };
import { buildCatalogue } from "./catalogue.ts";

type Vars = Record<string, string | number>;

const catalogue: unknown = buildCatalogue(en, localeFiles);

function lookup(key: string): string {
  let node: unknown = catalogue;
  for (const part of key.split(".")) {
    if (
      node === null ||
      typeof node !== "object" ||
      !Object.hasOwn(node, part)
    ) {
      throw new Error(`missing translation: ${key}`);
    }
    node = (node as Record<string, unknown>)[part];
  }
  if (typeof node !== "string") throw new Error(`missing translation: ${key}`);
  return node;
}

/**
 * The text for a dotted key, with {name} placeholders filled from vars.
 * Throws "missing translation: <key>" for an unknown key and for a placeholder with no value.
 */
export function t(key: string, vars?: Vars): string {
  return lookup(key).replace(/\{(\w+)\}/g, (_, name: string) => {
    if (vars === undefined || !Object.hasOwn(vars, name)) {
      throw new Error(`missing translation: ${key} (no value for {${name}})`);
    }
    return String(vars[name]);
  });
}
