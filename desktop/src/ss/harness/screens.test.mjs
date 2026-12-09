// The screen registry (screens.ts) is the one list the harness, the pixel check and the Electron harness (Task 10) share.
// These tests keep it honest: every entry has a board, a fixture and a screen file that follows the convention.
import assert from "node:assert/strict";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { scanScreenSource } from "../../../scripts/ss-screen-rules.mjs";
import { SCREENS } from "./screens.ts";

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, "../../../..");
const screensDir = path.resolve(here, "../screens");
const registrySource = readFileSync(path.join(here, "screens.ts"), "utf8");
// Phase 6 boards live one file per task in desktop/tests/visual/p6 (see screens.p6.ts), spread into SCREENS.
const p6Dir = path.resolve(repoRoot, "desktop", "tests", "visual", "p6");
const p6Source = readdirSync(p6Dir)
  .filter((f) => f.endsWith(".screens.ts"))
  .sort()
  .map((f) => readFileSync(path.join(p6Dir, f), "utf8"))
  .join("\n");
const keys = Object.keys(SCREENS);

test("the registry has at least one screen", () => {
  assert.ok(keys.length > 0);
});

test("every key is surface/Board and keys are sorted (one line each, merge friendly)", () => {
  for (const key of keys)
    assert.match(key, /^(admin|client|entrepreneur)\/[A-Za-z0-9]+$/, key);
  assert.deepEqual(keys, [...keys].sort(), "keep the registry sorted by key");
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
    assert.ok(
      existsSync(path.join(repoRoot, "ui-refs", "html", `${key}.html`)),
      `no board ui-refs/html/${key}.html`,
    );
  }
});

test("every entry loads its screen from screens/<Name>.tsx and takes <Name>Screen, with a <Name>.vm.ts beside it", () => {
  for (const key of keys) {
    const line = registrySource
      .split("\n")
      .find((l) => l.trimStart().startsWith(`"${key}":`));
    if (line === undefined) continue; // a Phase 6 board, checked in the next test
    const m =
      /import\("\.\.\/screens\/([A-Za-z0-9]+)\.tsx"\)\.then\(\(m\) => m\.([A-Za-z0-9]+)\)/.exec(
        line,
      );
    assert.ok(
      m,
      `${key}: use import("../screens/<Name>.tsx").then((m) => m.<Name>Screen)`,
    );
    assert.equal(
      m[2],
      `${m[1]}Screen`,
      `${key}: the component must be ${m[1]}Screen`,
    );
    assert.ok(
      existsSync(path.join(screensDir, `${m[1]}.tsx`)),
      `missing screens/${m[1]}.tsx`,
    );
    assert.ok(
      existsSync(path.join(screensDir, `${m[1]}.vm.ts`)),
      `missing screens/${m[1]}.vm.ts`,
    );
  }
});

test("every Phase 6 entry is one line in a p6/*.screens.ts file that loads an existing .tsx under src/ss and takes a ...Screen component", () => {
  for (const key of keys) {
    if (
      registrySource
        .split("\n")
        .some((l) => l.trimStart().startsWith(`"${key}":`))
    )
      continue;
    const line = p6Source
      .split("\n")
      .find((l) => l.trimStart().startsWith(`"${key}":`));
    assert.ok(
      line,
      `${key}: not in screens.ts and not written on one line in tests/visual/p6/*.screens.ts`,
    );
    const m =
      /import\("((?:\.\.\/)+)src\/ss\/([A-Za-z0-9/]+)\.tsx"\)\.then\(\(m\) => m\.([A-Za-z0-9]+Screen)\)/.exec(
        line,
      );
    assert.ok(
      m,
      `${key}: use import("../../../src/ss/<folder>/<Name>.tsx").then((m) => m.<Name>Screen)`,
    );
    assert.ok(
      existsSync(path.resolve(here, "..", `${m[2]}.tsx`)),
      `${key}: missing src/ss/${m[2]}.tsx`,
    );
  }
});

test("every loader is a function (loaded lazily, so Node never needs to parse JSX here)", () => {
  for (const key of keys) assert.equal(typeof SCREENS[key], "function", key);
});

test("screens use only the library and tokens (scripts/ss-screen-rules.mjs), and no em-dash", () => {
  const files = readdirSync(screensDir).filter(
    (f) => f.endsWith(".tsx") || f.endsWith(".ts"),
  );
  const problems = [];
  for (const file of files) {
    const source = readFileSync(path.join(screensDir, file), "utf8");
    if (source.includes("\u2014")) problems.push(`${file}: no em-dash`);
    for (const v of scanScreenSource(file, source)) {
      problems.push(`${file}:${v.line} ${v.rule}: ${v.message}`);
    }
  }
  assert.deepEqual(problems, []);
});
