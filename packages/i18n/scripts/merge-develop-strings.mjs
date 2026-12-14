#!/usr/bin/env node
// Re-run after every `git merge origin/develop` that conflicts in packages/i18n/locales/en.json.
//
// Develop keeps adding screen strings to the shared en.json. Here en.json holds only the keys a client-facing library
// component reads; screen copy lives in the per-surface files (see packages/i18n/README.md). This script moves what
// develop added since the last merged develop commit into the right ss-admin file, unchanged:
//
//   git merge origin/develop                     # conflicts in en.json
//   git checkout --ours packages/i18n/locales/en.json
//   ./bin/node packages/i18n/scripts/merge-develop-strings.mjs <last-merged-develop-sha> origin/develop
//   git add packages/i18n/locales desktop/src/ss/screens/Client.tsx && git commit
//
// <last-merged-develop-sha> is the develop commit the branch had merged before this one (its en.json is the base).
//
// What it does, in order, and where it ABORTS (writes nothing, exit 1):
//   1. Reads en.json at the base and at the develop ref (git show). A leaf develop removed aborts. A leaf develop
//      CHANGED (a brand rename, a typo) gets the new value in whichever file holds it here, but only when that file
//      still has the base value (or already the new one); anything else aborts.
//   2. The leaves develop added are deep-merged into ss-admin/legacy.en.json, unchanged. A leaf that exists on both
//      sides with two different values aborts.
//   3. A new leaf under a library group of en.json (fields, frames, lists, shells, status, surfaces) aborts: whether a
//      library component is client-facing (stays in en.json) or admin-only (ss-admin/library.en.json) is a decision.
//   4. The group `client` goes to ss-admin/client.en.json and is read as admin.client.* (client.* is reserved for the
//      client portal); the calls in desktop/src/ss/screens/Client.tsx are rewritten to match. A top-level `admin`
//      group aborts (reserved too). Another file that reads client.* keys is listed and fails the run.
//   5. Checks that the catalogue (en.json plus every locale file) holds every leaf of develop's en.json, with
//      client.* read as admin.client.*, and prints the key table.
import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
const loc = path.join(repo, "packages/i18n/locales");
const [baseRef, devRef] = process.argv.slice(2);
if (!baseRef || !devRef) {
  console.error("usage: merge-develop-strings.mjs <last-merged-develop-sha> <develop-ref>");
  process.exit(2);
}

const dump = (o) => `${JSON.stringify(o, null, 2)}\n`;
const show = (ref) =>
  JSON.parse(execFileSync("git", ["show", `${ref}:packages/i18n/locales/en.json`], { cwd: repo, encoding: "utf8", maxBuffer: 64 << 20 }));
const readJson = (file) => JSON.parse(readFileSync(file, "utf8"));
const flat = (o, p = "", out = {}) => {
  for (const [k, v] of Object.entries(o)) {
    const key = p ? `${p}.${k}` : k;
    if (v !== null && typeof v === "object") flat(v, key, out);
    else out[key] = v;
  }
  return out;
};
const fail = (message) => {
  console.error(`ABORT: ${message}`);
  process.exit(1);
};

const base = show(baseRef);
const dev = show(devRef);
const baseFlat = flat(base);
const devFlat = flat(dev);
const changed = Object.keys(devFlat).filter((k) => k in baseFlat && baseFlat[k] !== devFlat[k]);
const removed = Object.keys(baseFlat).filter((k) => !(k in devFlat));
if (removed.length) fail(`develop removed ${removed.length} key(s), for example ${removed[0]}`);

/** The nested part of `b` that `a` does not have. */
function added(a, b) {
  const out = {};
  for (const [k, v] of Object.entries(b)) {
    if (v !== null && typeof v === "object") {
      const sub = added(a?.[k] !== null && typeof a?.[k] === "object" ? a[k] : {}, v);
      if (Object.keys(sub).length) out[k] = sub;
    } else if (!(a && k in a)) out[k] = v;
  }
  return out;
}

/** Deep-merge src into dst; a leaf on both sides with two values aborts. */
function merge(dst, src, where, p = "") {
  for (const [k, v] of Object.entries(src)) {
    const key = p ? `${p}.${k}` : k;
    if (v !== null && typeof v === "object") {
      if (dst[k] === undefined) dst[k] = {};
      if (typeof dst[k] !== "object") fail(`${where}: ${key} is a leaf here and a group in develop`);
      merge(dst[k], v, where, key);
    } else if (k in dst) {
      if (dst[k] !== v) fail(`${where}: two different values for ${key}: ${JSON.stringify(dst[k])} and ${JSON.stringify(v)}`);
    } else dst[k] = v;
  }
}

const delta = added(base, dev);
const libraryGroups = Object.keys(readJson(path.join(loc, "en.json")));
const library = Object.keys(delta).filter((g) => libraryGroups.includes(g));
if (library.length)
  fail(`new keys under the library group(s) ${library.join(", ")}: decide per component whether they are client-facing (en.json) or admin-only (ss-admin/library.en.json)`);
if (delta.admin) fail("develop added a top-level `admin` group: admin.* is reserved for the per-screen ss-admin files");

const { client, ...screens } = delta;
const legacyFile = path.join(loc, "ss-admin/legacy.en.json");
const legacyRaw = readFileSync(legacyFile, "utf8");
const legacy = JSON.parse(legacyRaw);
if (dump(legacy) !== legacyRaw) fail("ss-admin/legacy.en.json is not in the 2-space JSON form this script writes");
merge(legacy, screens, "ss-admin/legacy.en.json");

const clientFile = path.join(loc, "ss-admin/client.en.json");
const clientDoc = readJson(clientFile);
if (client) merge(clientDoc, client, "ss-admin/client.en.json");

// Values develop changed: write the new value where this branch holds the leaf.
const libraryFile = path.join(loc, "ss-admin/library.en.json");
const enFile = path.join(loc, "en.json");
const docs = [
  [legacyFile, legacy, ""],
  [clientFile, clientDoc, "client."],
  [libraryFile, readJson(libraryFile), ""],
  [enFile, readJson(enFile), ""],
];
const touched = new Set([legacyFile]);
if (client) touched.add(clientFile);
for (const k of changed) {
  let done = false;
  for (const [file, doc, prefix] of docs) {
    if (prefix && !k.startsWith(prefix)) continue;
    const parts = (prefix ? k.slice(prefix.length) : k).split(".");
    let node = doc;
    for (const part of parts.slice(0, -1)) node = node?.[part];
    const last = parts.at(-1);
    if (node === null || typeof node !== "object" || !(last in node)) continue;
    if (node[last] === devFlat[k]) done = true;
    else if (node[last] === baseFlat[k]) {
      node[last] = devFlat[k];
      touched.add(file);
      done = true;
    } else fail(`develop changed ${k}, but ${path.relative(repo, file)} holds a third value: ${JSON.stringify(node[last])}`);
    break;
  }
  if (!done) fail(`develop changed ${k}, and no file here holds it`);
}
for (const [file, doc] of docs) {
  if (!touched.has(file)) continue;
  const raw = readFileSync(file, "utf8");
  if (file !== legacyFile && file !== clientFile && dump(JSON.parse(raw)) !== raw)
    fail(`${path.relative(repo, file)} is not in the 2-space JSON form this script writes`);
  writeFileSync(file, dump(doc));
}
if (changed.length) console.log(`values changed by develop and applied: ${changed.length}`);

// The admin Client screen reads client.* in develop; here the same keys are admin.client.*.
const clientScreen = path.join(repo, "desktop/src/ss/screens/Client.tsx");
const source = readFileSync(clientScreen, "utf8");
const rewritten = source.replace(/\bt\((["'`])client\./g, "t($1admin.client.");
if (rewritten !== source) writeFileSync(clientScreen, rewritten);

const strays = [];
const walk = (dir) => {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      if (entry.name !== "node_modules") walk(full);
    } else if (/\.(tsx?|mjs)$/.test(entry.name) && full !== clientScreen && /\bt\((["'`])client\./.test(readFileSync(full, "utf8")))
      strays.push(path.relative(repo, full));
  }
};
for (const dir of ["desktop/src", "packages/ui/src"]) walk(path.join(repo, dir));

// Check: the catalogue holds every leaf of develop's en.json (client.* as admin.client.*).
const { buildCatalogue } = await import(path.join(repo, "packages/i18n/src/catalogue.ts"));
const { readLocaleFiles } = await import(path.join(repo, "packages/i18n/src/files.node.ts"));
const catalogue = flat(buildCatalogue(readJson(path.join(loc, "en.json")), readLocaleFiles()));
const at = (k) => (k.startsWith("client.") ? `admin.${k}` : k);
const missing = Object.keys(devFlat).filter((k) => catalogue[at(k)] !== devFlat[k]);
const known = new Set(Object.keys(devFlat).map(at));
const extra = Object.keys(catalogue).filter((k) => !known.has(k));

let sum = 0;
const row = (name, file) => {
  const n = Object.keys(flat(readJson(file))).length;
  sum += n;
  console.log(`${name.padEnd(36)} ${n}`);
};
console.log(`develop en.json at ${devRef}`.padEnd(36), Object.keys(devFlat).length);
row("locales/en.json", path.join(loc, "en.json"));
for (const dir of ["ss-admin", "ss-client"])
  for (const f of readdirSync(path.join(loc, dir)).filter((x) => x.endsWith(".json")).sort()) row(`locales/${dir}/${f}`, path.join(loc, dir, f));
console.log(`${"sum across the files".padEnd(36)} ${sum}`);
console.log(`new leaves moved: ${Object.keys(flat(delta)).length}; develop leaves missing or different: ${missing.length}; extra: ${extra.length}`);
if (strays.length) fail(`these files read client.* keys outside Client.tsx: ${strays.join(", ")}`);
if (missing.length) fail(`missing, for example ${missing.slice(0, 5).join(", ")}`);
