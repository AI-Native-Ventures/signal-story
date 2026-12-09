// The screen registry (screens.ts) is the one list the harness, the pixel check and the Electron harness (Task 10) share.
// These tests keep it honest: every entry has a board, a fixture and a screen file that follows the convention.
import assert from "node:assert/strict";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { SCREENS } from "./screens.ts";

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, "../../../..");
const screensDir = path.resolve(here, "../screens");
const registrySource = readFileSync(path.join(here, "screens.ts"), "utf8");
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
    assert.ok(line, `${key}: write the entry on one line`);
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

test("every loader is a function (loaded lazily, so Node never needs to parse JSX here)", () => {
  for (const key of keys) assert.equal(typeof SCREENS[key], "function", key);
});

test("screens use only the library: no className, no Colony import, no em-dash", () => {
  const files = readdirSync(screensDir).filter(
    (f) => f.endsWith(".tsx") || f.endsWith(".ts"),
  );
  for (const file of files) {
    const source = readFileSync(path.join(screensDir, file), "utf8");
    assert.doesNotMatch(
      source,
      /className\s*=/,
      `${file}: no CSS class in a screen, use a library component`,
    );
    assert.doesNotMatch(source, /—/, `${file}: no em-dash`);
    for (const m of source.matchAll(/(?:from|import)\s+["']([^"']+)["']/g)) {
      const spec = m[1];
      const ok =
        spec === "react" ||
        spec === "@signal-story/ui" ||
        spec === "@signal-story/i18n" ||
        /^\.\/[A-Za-z0-9.]+\.(vm\.ts|tsx)$/.test(spec);
      assert.ok(
        ok,
        `${file}: import "${spec}" is not allowed (react, @signal-story/ui, @signal-story/i18n, sibling screen files)`,
      );
    }
  }
});
