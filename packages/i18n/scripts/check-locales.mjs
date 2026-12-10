// pnpm check:fr: is the French catalogue complete and clean?
//
// English is locales/en.json. French is every .json file under locales/fr/ (any nesting, merged by
// key). It fails (exit 1, one "key: reason" line per defect) when:
//   - an English key has no French key,
//   - the {placeholders} of a French value differ from the English ones,
//   - a French value holds an em-dash (U+2014),
//   - a French value is identical to the English one, for a key not on the allow list,
//   - a French key has no English key (a leftover after a rename or removal).
//
// The allow list is locales/fr/allow-identical.txt: one key per line, "prefix.*" for a whole group,
// "#" starts a comment. With no French file at all it says "no French catalogue yet" and exits 0,
// unless --require-french is passed. --locales <dir> checks another directory (the test fixtures).
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

// Built from the code point so this file itself holds no em-dash.
const EM_DASH = String.fromCodePoint(0x2014);
const ALLOW_FILE = "allow-identical.txt";

function parseArgs(argv) {
  const options = {
    locales: resolve(dirname(fileURLToPath(import.meta.url)), "..", "locales"),
    requireFrench: false,
  };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--require-french") {
      options.requireFrench = true;
    } else if (arg === "--locales") {
      const value = argv[++i];
      if (value === undefined) fail("--locales needs a directory");
      options.locales = resolve(value);
    } else {
      fail(`unknown argument: ${arg}`);
    }
  }
  return options;
}

function fail(message) {
  console.error(`check:fr: ${message}`);
  process.exit(1);
}

function readJson(path) {
  try {
    return JSON.parse(readFileSync(path, "utf8"));
  } catch (error) {
    return fail(`cannot read ${path}: ${error.message}`);
  }
}

/** Dotted key to string value. A value that is not a string or a group goes to `bad`. */
function flatten(node, prefix, out, bad) {
  for (const [name, value] of Object.entries(node)) {
    const key = prefix === "" ? name : `${prefix}.${name}`;
    if (typeof value === "string") {
      out.set(key, value);
    } else if (
      value !== null &&
      typeof value === "object" &&
      !Array.isArray(value)
    ) {
      flatten(value, key, out, bad);
    } else {
      bad.push(key);
    }
  }
}

function frenchFiles(dir) {
  if (!existsSync(dir)) return [];
  const files = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) files.push(...frenchFiles(path));
    else if (entry.name.endsWith(".json")) files.push(path);
  }
  return files.sort();
}

function readAllowList(dir) {
  const path = join(dir, ALLOW_FILE);
  if (!existsSync(path)) return { exact: new Set(), prefixes: [] };
  const exact = new Set();
  const prefixes = [];
  for (const raw of readFileSync(path, "utf8").split("\n")) {
    const line = raw.trim();
    if (line === "" || line.startsWith("#")) continue;
    if (line.endsWith(".*")) prefixes.push(line.slice(0, -1));
    else exact.add(line);
  }
  return { exact, prefixes };
}

function placeholders(text) {
  return new Set([...text.matchAll(/\{(\w+)\}/g)].map((m) => `{${m[1]}}`));
}

function showSet(set) {
  return set.size === 0 ? "none" : [...set].sort().join(" ");
}

function main() {
  const options = parseArgs(process.argv.slice(2));
  const frDir = join(options.locales, "fr");
  const files = frenchFiles(frDir);
  if (files.length === 0) {
    const message = "check:fr: no French catalogue yet";
    if (options.requireFrench) {
      console.error(`${message} (--require-french)`);
      process.exit(1);
    }
    console.log(`${message}, nothing to check`);
    return;
  }

  const problems = [];
  const en = new Map();
  const badEn = [];
  flatten(readJson(join(options.locales, "en.json")), "", en, badEn);
  for (const key of badEn) problems.push([key, "English value is not text"]);

  const fr = new Map();
  for (const file of files) {
    const here = new Map();
    const bad = [];
    flatten(readJson(file), "", here, bad);
    for (const key of bad) problems.push([key, "French value is not text"]);
    for (const [key, value] of here) {
      if (fr.has(key))
        problems.push([key, "defined in more than one French file"]);
      fr.set(key, value);
    }
  }

  const allow = readAllowList(frDir);
  const allowed = (key) =>
    allow.exact.has(key) ||
    allow.prefixes.some((prefix) => key.startsWith(prefix));

  for (const [key, english] of en) {
    if (!fr.has(key)) {
      problems.push([key, "missing in French"]);
      continue;
    }
    const french = fr.get(key);
    const want = placeholders(english);
    const have = placeholders(french);
    if (showSet(want) !== showSet(have)) {
      problems.push([
        key,
        `placeholders differ (English ${showSet(want)}, French ${showSet(have)})`,
      ]);
    }
    if (french === english && !allowed(key)) {
      problems.push([
        key,
        "French text is identical to English (translate it or allow it)",
      ]);
    }
  }
  for (const [key, french] of fr) {
    if (!en.has(key)) problems.push([key, "French key has no English key"]);
    if (french.includes(EM_DASH))
      problems.push([key, "French text holds an em-dash"]);
  }

  if (problems.length > 0) {
    problems.sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0));
    for (const [key, reason] of problems) console.error(`${key}: ${reason}`);
    console.error(`check:fr: ${problems.length} problem(s)`);
    process.exit(1);
  }
  console.log(`check:fr: French catalogue is complete (${en.size} keys)`);
}

main();
