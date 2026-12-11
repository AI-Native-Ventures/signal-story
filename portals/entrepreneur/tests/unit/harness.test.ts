// The entrepreneur screen registry (harness/registry.ts) is the one list the harness and the pixel check share. These tests
// keep it honest: every entry has a board, a fixture and a screen file that follows the convention, and every screen file
// is built from the library and tokens only (tools/pixel/ss-screen-rules.mjs, the same scan as the desktop's and the
// client portal's). The registry is empty until the first screen task adds its line, so the entry rules are also proved on
// a throwaway folder that holds one complete entry.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "node:test";
import { scanScreenSource } from "../../../../tools/pixel/ss-screen-rules.mjs";
import { REF_SELECTORS, SCREENS } from "../../harness/registry.ts";
import { entrepreneurRoot, readRegistrySource, registryProblems, repoRoot } from "./registry-checks.ts";

const keys = Object.keys(SCREENS);
const source = readRegistrySource();
const LINE = `  "entrepreneur/Terms": () => import("../src/screens/Terms.tsx").then((m) => m.TermsScreen),\n`;

/** A throwaway repo and portal with one complete entrepreneur/Terms entry, so the rules have something real to pass. */
function withCompleteEntry(run: (roots: { repo: string; entrepreneur: string }) => void) {
  const dir = mkdtempSync(path.join(tmpdir(), "ss-entrepreneur-registry-"));
  try {
    const repo = path.join(dir, "repo");
    const entrepreneur = path.join(dir, "portal");
    for (const d of [
      path.join(repo, "ui-refs", "fixtures", "entrepreneur"),
      path.join(repo, "ui-refs", "html", "entrepreneur"),
      path.join(entrepreneur, "src", "screens"),
    ])
      mkdirSync(d, { recursive: true });
    writeFileSync(path.join(repo, "ui-refs", "fixtures", "entrepreneur", "Terms.json"), "{}");
    writeFileSync(path.join(repo, "ui-refs", "html", "entrepreneur", "Terms.html"), "<div></div>");
    writeFileSync(path.join(entrepreneur, "src", "screens", "Terms.tsx"), "");
    writeFileSync(path.join(entrepreneur, "src", "screens", "Terms.vm.ts"), "");
    run({ repo, entrepreneur });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("every key is entrepreneur/Board and keys are sorted (one line each, merge friendly)", () => {
  for (const key of keys) assert.match(key, /^entrepreneur\/[A-Za-z0-9]+$/, key);
  assert.deepEqual(keys, [...keys].sort(), "keep the registry sorted by key");
});

test("every registry entry has a fixture file, a board, and a screen file with its VM", () => {
  assert.deepEqual(registryProblems(keys, source), []);
});

test("a complete entry passes, an entry without a fixture, a board or a file is refused", () => {
  withCompleteEntry((roots) => {
    assert.deepEqual(registryProblems(["entrepreneur/Terms"], LINE, roots), []);
    const wrongKey = registryProblems(["client/Terms"], LINE, roots);
    assert.ok(wrongKey.some((p) => p.startsWith("bad key client/Terms")), wrongKey.join(" | "));
    const none = `  "entrepreneur/Nofixture": () => import("../src/screens/Nofixture.tsx").then((m) => m.NofixtureScreen),\n`;
    const problems = registryProblems(["entrepreneur/Nofixture"], none, roots);
    assert.ok(problems.includes("no fixture for entrepreneur/Nofixture"), problems.join(" | "));
    assert.ok(problems.includes("no board for entrepreneur/Nofixture"), problems.join(" | "));
    assert.ok(problems.includes("entrepreneur/Nofixture: missing src/screens/Nofixture.tsx"), problems.join(" | "));
    assert.ok(problems.includes("entrepreneur/Nofixture: missing src/screens/Nofixture.vm.ts"), problems.join(" | "));
  });
});

test("an entry that does not load screens/<Name>.tsx as <Name>Screen is refused", () => {
  withCompleteEntry((roots) => {
    const wrongName = `  "entrepreneur/Terms": () => import("../src/screens/Terms.tsx").then((m) => m.Other),\n`;
    assert.ok(registryProblems(["entrepreneur/Terms"], wrongName, roots).some((p) => p.includes("must be TermsScreen")));
    const twoLines = `  "entrepreneur/Terms": () =>\n    import("../src/screens/Terms.tsx").then((m) => m.TermsScreen),\n`;
    assert.ok(registryProblems(["entrepreneur/Terms"], twoLines, roots).some((p) => p.includes("one line")));
  });
});

test("every entry's fixture is a JSON object (the VM itself, no wrapper)", () => {
  for (const key of keys) {
    const vm = JSON.parse(readFileSync(path.join(repoRoot, "ui-refs", "fixtures", `${key}.json`), "utf8"));
    assert.ok(vm !== null && typeof vm === "object" && !Array.isArray(vm), `${key}: fixture must be a JSON object`);
  }
});

test("a ref selector is only for a registered board", () => {
  for (const key of Object.keys(REF_SELECTORS)) assert.ok(keys.includes(key), `REF_SELECTORS has ${key}, which is not registered`);
});

test("screens use only the library and tokens (tools/pixel/ss-screen-rules.mjs), and no em-dash", () => {
  const dir = path.join(entrepreneurRoot, "src", "screens");
  const problems: string[] = [];
  for (const file of readdirSync(dir).filter((f) => f.endsWith(".tsx") || f.endsWith(".ts"))) {
    // Test files may import testing tools, and route files (X.route.ts) import the router: the scan is for the screens and
    // their view models.
    if (/\.test\.tsx?$/.test(file) || /\.route\.ts$/.test(file)) continue;
    const text = readFileSync(path.join(dir, file), "utf8");
    if (text.includes(String.fromCharCode(0x2014))) problems.push(`${file}: no em-dash`);
    for (const v of scanScreenSource(file, text, { keys: { surface: "entrepreneur" } }))
      problems.push(`${file}:${v.line} ${v.rule}: ${v.message}`);
  }
  assert.deepEqual(problems, []);
});

test("the scan is real: a screen with a class, a literal colour and a client string is refused under the entrepreneur surface", () => {
  const bad = `import { t } from "@signal-story/i18n";\nexport const X = () => <p className="a" style={{ color: "#fff" }}>{t("client.terms.title")}</p>;\n`;
  const rules = scanScreenSource("Bad.tsx", bad, { keys: { surface: "entrepreneur" } }).map((v) => v.rule);
  assert.ok(rules.includes("no-class") && rules.includes("no-colour") && rules.includes("foreign-key"), rules.join(","));
});
