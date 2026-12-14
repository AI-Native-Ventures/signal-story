// The screen registry (screens.ts plus tests/visual/p6/*.screens.ts) is the one list the harness, the pixel check and the
// Electron harness (Task 10) share. These tests keep it honest: every entry has a board, a fixture and a screen file that
// follows the convention. The source order and the entry shapes are read from the SOURCE TEXT, never from the merged
// runtime object (which is sorted for display and so could not fail).
import assert from "node:assert/strict";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { boardOf } from "../../../../tools/pixel/ss-board.mjs";
import {
  SCREENS_BASE_SOURCE_FILE,
  checkRegisteredScreens,
  duplicateKeys,
  parseRegistry,
  readRegistry,
} from "../../../scripts/ss-registry.mjs";
import { scanScreenSource } from "../../../../tools/pixel/ss-screen-rules.mjs";
import { SCREENS_P6 } from "../../../tests/visual/screens.p6.ts";
import { REF_SELECTORS, SCREENS, SCREENS_BASE } from "./screens.ts";

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, "../../../..");
const screensDir = path.resolve(here, "../screens");
const entries = readRegistry(repoRoot);
const baseEntries = entries.filter((e) => e.from === SCREENS_BASE_SOURCE_FILE);
const p6Entries = entries.filter((e) => e.from !== SCREENS_BASE_SOURCE_FILE);
const keys = Object.keys(SCREENS);

test("the registry has at least one screen", () => {
  assert.ok(keys.length > 0);
});

test("every key is surface/Board", () => {
  for (const key of keys)
    assert.match(key, /^(admin|client|entrepreneur)\/[A-Za-z0-9]+$/, key);
});

test("the keys written in screens.ts are sorted, one line each (merge friendly): read from the source text", () => {
  const written = baseEntries.map((e) => e.key);
  assert.deepEqual(written, [...written].sort(), "keep screens.ts sorted");
  assert.equal(new Set(written).size, written.length);
});

test("the keys in each p6/*.screens.ts file are sorted: read from the source text", () => {
  for (const from of new Set(p6Entries.map((e) => e.from))) {
    const written = p6Entries.filter((e) => e.from === from).map((e) => e.key);
    assert.deepEqual(written, [...written].sort(), `keep ${from} sorted`);
  }
});

test("every key the runtime registry holds is written on one line in a source file, and nothing else is", () => {
  const written = entries.map((e) => e.key).sort();
  assert.deepEqual(
    keys,
    written,
    "a key whose line the reader cannot parse (wrong import shape, split over lines) shows up here",
  );
});

test("no board is written in two source files", () => {
  assert.deepEqual(duplicateKeys(entries), []);
});

test("SCREENS is the Phase 1 to 5 entries plus SCREENS_P6, each loader the one its file wrote", () => {
  assert.deepEqual(
    Object.keys(SCREENS),
    [...Object.keys(SCREENS_BASE), ...Object.keys(SCREENS_P6)].sort(),
  );
  for (const [key, load] of Object.entries(SCREENS_BASE))
    assert.equal(SCREENS[key], load, key);
  for (const [key, load] of Object.entries(SCREENS_P6))
    assert.equal(SCREENS[key], load, key);
});

test("every entry has a fixture file holding a JSON object", () => {
  for (const key of keys) {
    const file = path.join(repoRoot, "ui-refs", "fixtures", `${key}.json`);
    assert.ok(existsSync(file), `missing fixture ui-refs/fixtures/${key}.json`);
    const vm = JSON.parse(readFileSync(file, "utf8"));
    assert.ok(
      vm !== null && typeof vm === "object" && !Array.isArray(vm),
      `${key}: fixture must be a JSON object`,
    );
  }
});

test("every entry has a board in ui-refs/html", () => {
  for (const key of keys) {
    // A crop screen has its own key and names the board it crops (REF_SELECTORS[key].board).
    const board = boardOf(key, REF_SELECTORS).path;
    assert.ok(
      existsSync(path.join(repoRoot, "ui-refs", "html", `${board}.html`)),
      `no board ui-refs/html/${board}.html`,
    );
  }
});

test("a screens.ts entry loads screens/<Name>.tsx and takes <Name>Screen", () => {
  for (const e of baseEntries) {
    assert.equal(
      e.dir,
      "desktop/src/ss/screens",
      `${e.key}: use ../screens/<Name>.tsx`,
    );
    assert.equal(
      e.component,
      `${e.file}Screen`,
      `${e.key}: the component must be ${e.file}Screen`,
    );
  }
});

test("a Phase 6 entry loads a .tsx under src/ss and takes a ...Screen component", () => {
  for (const e of p6Entries) {
    assert.notEqual(
      e.dir,
      "desktop/src/ss/screens",
      `${e.key}: Phase 6 screens live in their own folder`,
    );
    assert.match(
      e.component ?? "",
      /Screen$/,
      `${e.key}: the component must end in Screen`,
    );
  }
});

test("a crop entry is in the registry, names a real board and a screen element to compare", () => {
  for (const [key, ref] of Object.entries(REF_SELECTORS)) {
    assert.ok(
      keys.includes(key),
      `REF_SELECTORS "${key}" is not in the registry`,
    );
    if (ref.board === undefined) continue;
    assert.ok(ref.shot, `${key}: a crop (board) needs a shot selector`);
    const surface = key.split("/")[0];
    assert.ok(
      existsSync(
        path.join(repoRoot, "ui-refs", "html", surface, `${ref.board}.html`),
      ),
      `${key}: no board ${ref.board}`,
    );
  }
});

test("every loader is a function (loaded lazily, so Node never needs to parse JSX here)", () => {
  for (const key of keys) assert.equal(typeof SCREENS[key], "function", key);
});

test("every registered screen, wherever it lives, keeps the screen rules: library and tokens only, no em-dash, a .vm.ts beside it, the component exported", () => {
  assert.deepEqual(checkRegisteredScreens(entries, repoRoot), []);
});

test("every file in screens/ uses only the library and tokens (tools/pixel/ss-screen-rules.mjs), and no em-dash", () => {
  const files = readdirSync(screensDir).filter(
    (f) => f.endsWith(".tsx") || f.endsWith(".ts"),
  );
  const problems = [];
  for (const file of files) {
    const source = readFileSync(path.join(screensDir, file), "utf8");
    if (source.includes(String.fromCodePoint(0x2014)))
      problems.push(`${file}: no em-dash`);
    for (const v of scanScreenSource(file, source, {
      keys: { surface: "admin", legacyKeys: true },
      dir: screensDir,
    })) {
      problems.push(`${file}:${v.line} ${v.rule}: ${v.message}`);
    }
  }
  assert.deepEqual(problems, []);
});

test("parseRegistry reads the real source of both shapes", () => {
  const real = parseRegistry(
    readFileSync(path.join(repoRoot, SCREENS_BASE_SOURCE_FILE), "utf8"),
  );
  assert.equal(real.length, Object.keys(SCREENS_BASE).length);
});
