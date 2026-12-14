// The client screen registry (harness/registry.ts) is the one list the harness and the pixel check share. These tests
// keep it honest: every entry has a board, a fixture and a screen file that follows the convention, and every screen
// file is built from the library and tokens only (tools/pixel/ss-screen-rules.mjs, the same scan as the desktop's).
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { scanScreenSource } from "../../../../tools/pixel/ss-screen-rules.mjs";
import { REF_SELECTORS, SCREENS } from "../../harness/registry.ts";
import { clientRoot, readRegistrySource, registryProblems, repoRoot } from "./registry-checks.ts";

const keys = Object.keys(SCREENS);
const source = readRegistrySource();

test("the registry has at least one screen", () => {
  assert.ok(keys.length > 0);
});

test("every key is client/Board and keys are sorted (one line each, merge friendly)", () => {
  for (const key of keys) assert.match(key, /^client\/[A-Za-z0-9]+$/, key);
  assert.deepEqual(keys, [...keys].sort(), "keep the registry sorted by key");
});

test("every registry entry has a fixture file, a board, and a screen file with its VM", () => {
  assert.deepEqual(registryProblems(keys, source), []);
});

test("an entry without a fixture fails with no fixture for client/<Board>", () => {
  const fake = `  "client/Terms": () => import("../src/screens/Terms.tsx").then((m) => m.TermsScreen),\n`;
  assert.deepEqual(registryProblems(["client/Terms"], fake), []);
  const problems = registryProblems(["client/Nofixture"], `  "client/Nofixture": () => import("../src/screens/Nofixture.tsx").then((m) => m.NofixtureScreen),\n`);
  assert.ok(problems.includes("no fixture for client/Nofixture"), problems.join(" | "));
});

test("an entry that does not load screens/<Name>.tsx as <Name>Screen is refused", () => {
  const wrongName = `  "client/Terms": () => import("../src/screens/Terms.tsx").then((m) => m.Other),\n`;
  assert.ok(registryProblems(["client/Terms"], wrongName).some((p) => p.includes("must be TermsScreen")));
  const twoLines = `  "client/Terms": () =>\n    import("../src/screens/Terms.tsx").then((m) => m.TermsScreen),\n`;
  assert.ok(registryProblems(["client/Terms"], twoLines).some((p) => p.includes("one line")));
});

test("every entry's fixture is a JSON object (the VM itself, no wrapper)", () => {
  for (const key of keys) {
    const vm = JSON.parse(
      readFileSync(path.join(repoRoot, "ui-refs", "fixtures", `${key}.json`), "utf8"),
    );
    assert.ok(vm !== null && typeof vm === "object" && !Array.isArray(vm), `${key}: fixture must be a JSON object`);
  }
});

test("a ref selector is only for a registered board", () => {
  for (const key of Object.keys(REF_SELECTORS)) assert.ok(keys.includes(key), `REF_SELECTORS has ${key}, which is not registered`);
});

test("screens use only the library and tokens (tools/pixel/ss-screen-rules.mjs), and no em-dash", () => {
  const dir = path.join(clientRoot, "src", "screens");
  const problems: string[] = [];
  for (const file of readdirSync(dir).filter((f) => f.endsWith(".tsx") || f.endsWith(".ts"))) {
    // Test files may import testing tools; the scan is for the screens and their view models.
    if (/\.test\.tsx?$/.test(file)) continue;
    const text = readFileSync(path.join(dir, file), "utf8");
    if (text.includes(String.fromCharCode(0x2014))) problems.push(`${file}: no em-dash`);
    for (const v of scanScreenSource(file, text, { keys: { surface: "client" } })) problems.push(`${file}:${v.line} ${v.rule}: ${v.message}`);
  }
  assert.deepEqual(problems, []);
});
