// R42: the entrepreneur portal bundle holds the entrepreneur strings only. @signal-story/i18n picks its string files by the resolve
// condition "ss-entrepreneur" (portals/entrepreneur/vite.config.ts); the shared locales/en.json holds only keys a phone-facing
// component reads; everything an admin screen or an admin-only library component reads is in an ss-admin file. So no
// admin copy (ss-admin/legacy.en.json, ss-admin/library.en.json, ...) reaches an entrepreneur's phone, and no client portal copy either.
// This builds the real portal with its production config (minified, as shipped; both entries, in memory, nothing
// written) and reads EVERY output, chunks and assets (JSON included). Falsifiable: put an unconditional import of an
// admin file back into packages/i18n/src/index.ts, or write an admin sentence into an entrepreneur screen (as a template
// literal, or as "a" + "b"), and it fails.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { build } from "vite";

const locales = path.resolve(import.meta.dirname, "../../../../packages/i18n/locales");

/** A value this long (or longer) is matched as a substring: a sentence cannot hide by being glued to other text. */
export const LONG = 20;

type Built = {
  modules: string[];
  /** Every output as text, with JS escapes (\uXXXX, \xXX, \", \\, \n) undone: all chunks and all assets. */
  all: string;
  /** The rendered code of the shared library (packages/ui/src) and of third-party code (node_modules: react, the router).
   * Never an entrepreneur screen, never portal code, never a locale file. */
  libraryCode: string;
};

/** Undo the escapes a bundler or a JSON stringifier writes, so "café" and "caf\xe9" are read as "café". */
export function unescapeJs(text: string): string {
  return text.replace(/\\(?:u([0-9a-fA-F]{4})|x([0-9a-fA-F]{2})|(["'`\\/])|([nrt]))/g, (_m, u, x, q, c) => {
    if (u !== undefined) return String.fromCharCode(Number.parseInt(u, 16));
    if (x !== undefined) return String.fromCharCode(Number.parseInt(x, 16));
    if (q !== undefined) return q;
    return c === "n" ? "\n" : c === "r" ? "\r" : "\t";
  });
}

async function buildPortalOnce(): Promise<Built> {
  const result = await build({
    configFile: path.resolve(import.meta.dirname, "../../vite.config.ts"),
    logLevel: "silent",
    // minify is the config's own default (on), as in the shipped build. assetsInlineLimit 0 makes every asset a real
    // output file (no data: URI), so the test reads it as text instead of a base64 or %-encoded blob.
    // The probe entry keeps the string catalogue in the build while the portal has no screen of its own (see the probe file).
    build: {
      write: false,
      assetsInlineLimit: 0,
      rollupOptions: { input: { probe: path.resolve(import.meta.dirname, "probe/i18n-entry.ts") } },
    },
  });
  const outputs = (Array.isArray(result) ? result : [result]).flatMap((r) => ("output" in r ? r.output : []));
  const text = (source: string | Uint8Array) =>
    typeof source === "string" ? source : new TextDecoder("utf-8", { fatal: false }).decode(source);
  const chunks = outputs.filter((o) => o.type === "chunk");
  const all = outputs.map((o) => unescapeJs(o.type === "chunk" ? o.code : text(o.source))).join("\n");
  return {
    modules: chunks.flatMap((c) => Object.keys(c.modules)),
    all,
    libraryCode: unescapeJs(
      chunks
        .flatMap((c) => Object.entries(c.modules))
        .filter(([id]) => id.includes("/packages/ui/src/") || id.includes("/node_modules/"))
        .map(([, m]) => m.code ?? "")
        .join("\n"),
    ),
  };
}

// One production build for every assertion below (a build is seconds of CI time): the tests only read the output.
let built: Promise<Built> | undefined;
const buildPortal = (): Promise<Built> => {
  built ??= buildPortalOnce();
  return built;
};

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
 * Every string of the harness fixtures (ui-refs/fixtures/entrepreneur/*.json). The build holds the harness entry, which loads
 * them as JSON files: they are the boards' own sample data (names, amounts, "Paid"), the entrepreneur portal's words, so a
 * board word that an admin screen also uses ("Paid", "Practice call") is not a leak.
 */
const fixturesDir = path.resolve(import.meta.dirname, "../../../../ui-refs/fixtures/entrepreneur");
const fixtureLeaves = () =>
  readdirSync(fixturesDir)
    .filter((f) => f.endsWith(".json"))
    .flatMap((f) => leaves(path.join(fixturesDir, f)));

/** The ways a short string stands in built code: a whole literal in double, single or backtick quotes. */
const literals = (value: string) => [`"${value}"`, `'${value}'`, `\`${value}\``];

/** Is `value` in `text`? A long value as a substring (it may be glued into a longer string), a short one as a whole literal. */
export function appearsIn(text: string, value: string): boolean {
  return value.length >= LONG ? text.includes(value) : literals(value).some((f) => text.includes(f));
}

/** Every key name (not value) of a JSON file, at any depth. */
function keyNames(file: string): string[] {
  const out: string[] = [];
  const walk = (node: unknown) => {
    if (node !== null && typeof node === "object")
      for (const [k, v] of Object.entries(node)) {
        out.push(k);
        walk(v);
      }
  };
  walk(JSON.parse(readFileSync(file, "utf8")));
  return out;
}

test("the entrepreneur bundle loads files.entrepreneur.ts and no admin or all-folders string list", { timeout: 180_000 }, async () => {
  const { modules, all } = await buildPortal();
  const lists = modules.filter((m) => /packages\/i18n\/src\/files\.(?:vite|client|entrepreneur|admin|node)\.ts$/.test(m));
  assert.deepEqual(
    lists.map((m) => path.basename(m)).sort(),
    ["files.entrepreneur.ts"],
    `the bundle must hold one locale list, the entrepreneur one: ${lists.join(", ")}`,
  );
  // Every ss-entrepreneur file is in the bundle (none yet: the first screen task adds one, and then this holds it).
  for (const file of jsonIn("ss-entrepreneur"))
    assert.ok(modules.some((m) => m.endsWith(`locales/ss-entrepreneur/${path.basename(file)}`)), `${path.basename(file)} is in the bundle`);
  assert.equal(modules.filter((m) => m.includes("locales/ss-client/")).length, 0, "no ss-client file in the entrepreneur bundle");
  assert.ok(!all.includes("locales/ss-client/"), "no ss-client path in the entrepreneur bundle");
  assert.equal(modules.filter((m) => m.includes("locales/ss-admin/")).length, 0, "no ss-admin file in the entrepreneur bundle");
  assert.ok(!all.includes("locales/ss-admin/"), "no ss-admin path in the entrepreneur bundle");
});

test("no admin string is in the entrepreneur bundle: every ss-admin value, in any output", { timeout: 180_000 }, async () => {
  const { all, libraryCode } = await buildPortal();
  const admin = jsonIn("ss-admin").flatMap(leaves);
  assert.ok(admin.length > 500, `the admin string files are read (${admin.length} values)`);
  // A value the entrepreneur portal may legitimately hold (also in en.json, which only holds keys a client-facing component reads, or
  // in an ss-entrepreneur file) is not evidence of a leak. Nothing else is skipped except a SHORT value that the shared library
  // (packages/ui/src) or third-party code (node_modules: "None", "Pause", "Home" in react and the router) writes as a
  // whole literal. An entrepreneur screen never earns that skip: a short admin value written into a screen is a leak, and a
  // long value found anywhere is a leak. The key NAMES of the ss-entrepreneur files are also allowed: a screen writes its own
  // ids as literals (a screen's own ids are ss-entrepreneur keys), and a short admin word may
  // coincide with one ("posts"); that is the portal's own name, not admin copy.
  const allowed = new Set([
    ...leaves(path.join(locales, "en.json")),
    ...jsonIn("ss-entrepreneur").flatMap(leaves),
    ...jsonIn("ss-entrepreneur").flatMap(keyNames),
    ...fixtureLeaves(),
  ]);
  const leaked = [...new Set(admin)].filter(
    (v) => !allowed.has(v) && appearsIn(all, v) && (v.length >= LONG || !appearsIn(libraryCode, v)),
  );
  assert.deepEqual(leaked, [], `admin copy found in the entrepreneur bundle: ${leaked.slice(0, 5).join(" | ")}`);

  // Named sentinels, so a change to the walk above cannot silently empty the check: a short one, a long one, and the
  // two admin-only library groups that used to sit in en.json.
  for (const sentinel of ["Add lead", "Find your next client."]) assert.ok(admin.includes(sentinel), sentinel);
  assert.ok(!all.includes("Add lead"), "\"Add lead\" (admin copy) must not be in the entrepreneur bundle");
  assert.ok(!all.includes("Find your next client"), "\"Find your next client.\" (admin copy) must not be in the entrepreneur bundle");
  // The admin-only library copy (AdminNav, SettingsLayout, ...) is in an ss-admin file, so the loop above checks it too.
  const library = leaves(path.join(locales, "ss-admin", "library.en.json"));
  assert.ok(library.length > 30 && library.every((v) => admin.includes(v)), "ss-admin/library.en.json is part of the checked values");
  assert.ok(library.some((v) => v.length >= LONG), "the library file holds long values, matched as substrings");
});

test("no client portal string is in the entrepreneur bundle: every ss-client value, in any output", { timeout: 180_000 }, async () => {
  const { all, libraryCode } = await buildPortal();
  const client = jsonIn("ss-client").flatMap(leaves);
  assert.ok(client.length > 5, `the client string files are read (${client.length} values)`);
  const allowed = new Set([
    ...leaves(path.join(locales, "en.json")),
    ...jsonIn("ss-entrepreneur").flatMap(leaves),
    ...jsonIn("ss-entrepreneur").flatMap(keyNames),
    ...fixtureLeaves(),
  ]);
  const leaked = [...new Set(client)].filter(
    (v) => !allowed.has(v) && appearsIn(all, v) && (v.length >= LONG || !appearsIn(libraryCode, v)),
  );
  assert.deepEqual(leaked, [], `client copy found in the entrepreneur bundle: ${leaked.slice(0, 5).join(" | ")}`);
  assert.ok(client.some((v) => v.length >= LONG), "the client files hold long values, matched as substrings");
});

test("the matcher: long values match as substrings, short ones as whole literals, escapes are undone", () => {
  const long = "Sending is paused. Nothing goes out until you resume.";
  assert.ok(long.length >= LONG);
  assert.ok(appearsIn(`x="Note: ${long} Thanks"`, long), "a long sentence glued into a longer string");
  assert.ok(appearsIn(`x=\`${long}\``, long), "a long sentence in a template literal");
  assert.ok(!appearsIn(`x="Plan ahead and send people on their way"`, "Plan"), "a short word inside a sentence is no match");
  assert.ok(appearsIn(`x="Plan"`, "Plan") && appearsIn(`x='Plan'`, "Plan") && appearsIn("x=`Plan`", "Plan"));
  assert.equal(unescapeJs(String.raw`café \xe9 \"q\" a\\b`), 'café é "q" a\\b');
  assert.ok(appearsIn(unescapeJs(String.raw`JSON.parse("{\"a\":\"Add lead\"}")`), "Add lead"), "a JSON.parse string holds the value in its escaped form");
});
