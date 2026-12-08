// Every UI string goes through t(key). English only for now; French arrives later as another file
// in ../locales with the same keys.
import en from "../locales/en.json" with { type: "json" };

type Vars = Record<string, string | number>;

const catalogue: unknown = en;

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
