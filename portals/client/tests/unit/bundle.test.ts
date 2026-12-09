// R42: the client portal bundle holds the client strings only. @signal-story/i18n picks its string files by the resolve
// condition "ss-client" (portals/client/vite.config.ts), and the shared locales/en.json holds the library's own keys
// only, so no admin screen copy (ss-admin files, including ss-admin/legacy.en.json) reaches an owner's phone.
// This builds the real portal (both entries, in memory, nothing written) and reads which modules and which strings
// went in. Falsifiable: put an unconditional import of an admin file back into packages/i18n/src/index.ts and it fails.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { build } from "vite";

const locales = path.resolve(import.meta.dirname, "../../../../packages/i18n/locales");

type Built = {
  modules: string[];
  /** Every chunk, as built. */
  code: string;
  /** The rendered code of the modules that are not locale files: the library and the screens (a word like "Cancel" is there on its own). */
  codeOutsideLocales: string;
};

async function buildPortal(): Promise<Built> {
  const result = await build({
    configFile: path.resolve(import.meta.dirname, "../../vite.config.ts"),
    logLevel: "silent",
    build: { write: false, minify: false },
  });
  const outputs = (Array.isArray(result) ? result : [result]).flatMap((r) => ("output" in r ? r.output : []));
  const chunks = outputs.filter((o) => o.type === "chunk");
  return {
    modules: chunks.flatMap((c) => Object.keys(c.modules)),
    code: chunks.map((c) => c.code).join("\n"),
    codeOutsideLocales: chunks
      .flatMap((c) => Object.entries(c.modules))
      .filter(([id]) => !id.includes("/locales/"))
      .map(([, m]) => m.code ?? "")
      .join("\n"),
  };
}

/** Every string leaf of a JSON file. */
function leaves(file: string): string[] {
  const out: string[] = [];
  const walk = (node: unknown) => {
    if (typeof node === "string") out.push(node);
    else if (node !== null && typeof node === "object") for (const v of Object.values(node)) walk(v);
  };
  walk(JSON.parse(readFileSync(file, "utf8")));
  return out;
}

const jsonIn = (dir: string) =>
  readdirSync(path.join(locales, dir))
    .filter((f) => f.endsWith(".json"))
    .map((f) => path.join(locales, dir, f));

/**
 * A string as it stands in built code: a whole quoted literal (double, single or backtick quotes; JSON-escaped, or raw
 * between the quotes). Whole literals, not substrings: "Plan" is inside many longer client sentences and is no leak.
 */
const forms = (value: string) => {
  const escaped = JSON.stringify(value).slice(1, -1);
  return [escaped, value].flatMap((body) => [`"${body}"`, `'${body}'`, `\`${body}\``]);
};

test("the client bundle loads files.client.ts and no admin or all-folders string list", { timeout: 120_000 }, async () => {
  const { modules, code } = await buildPortal();
  const lists = modules.filter((m) => /packages\/i18n\/src\/files\.(?:vite|client|admin|node)\.ts$/.test(m));
  assert.deepEqual(
    lists.map((m) => path.basename(m)).sort(),
    ["files.client.ts"],
    `the bundle must hold one locale list, the client one: ${lists.join(", ")}`,
  );
  assert.ok(modules.some((m) => m.endsWith("locales/ss-client/terms.en.json")), "the client Terms strings are in the bundle");
  assert.equal(modules.filter((m) => m.includes("locales/ss-admin/")).length, 0, "no ss-admin file in the client bundle");
  assert.ok(!code.includes("locales/ss-admin/"), "no ss-admin path in the client bundle code");
});

test("no admin screen string is in the client bundle: every ss-admin value, none of them found in any chunk", { timeout: 120_000 }, async () => {
  const { code, codeOutsideLocales } = await buildPortal();
  const admin = jsonIn("ss-admin").flatMap(leaves);
  assert.ok(admin.length > 50, `the admin string files are read (${admin.length} values)`);
  // A value the client may legitimately hold (also in en.json or in an ss-client file) is not evidence of a leak, nor is a
  // short word the library or a screen writes in its own code ("Cancel"). Which locale modules went in is asserted above.
  const allowed = new Set([...leaves(path.join(locales, "en.json")), ...jsonIn("ss-client").flatMap(leaves)]);
  const found = (text: string, v: string) => forms(v).some((f) => text.includes(f));
  const leaked = [...new Set(admin)].filter((v) => !allowed.has(v) && found(code, v) && !found(codeOutsideLocales, v));
  assert.deepEqual(leaked, [], `admin copy found in the client bundle: ${leaked.slice(0, 5).join(" | ")}`);

  // One named sentinel, so a change to the walk above cannot silently empty the check.
  assert.ok(admin.includes("Add lead"), "the sentinel \"Add lead\" is an admin string");
  assert.ok(!code.includes("Add lead"), "\"Add lead\" (admin copy) must not be in the client bundle");
  assert.ok(!code.includes("Find your next client"), "\"Find your next client.\" (admin copy) must not be in the client bundle");
});
