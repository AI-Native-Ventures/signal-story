// The registry reader and the rules every registered screen keeps, wherever the file lives (ss-registry.mjs).
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, test } from "node:test";
import {
  checkRegisteredScreens,
  duplicateKeys,
  parseRegistry,
} from "./ss-registry.mjs";

const PHASE1 = `
  "admin/Home": () => import("../screens/Home.tsx").then((m) => m.HomeScreen),
  "admin/SignInSent": () => import("../screens/SignIn.tsx").then((m) => m.SignInScreen),
`;
const PHASE6 = `
  "admin/Agent": () => import("../../../src/ss/agents/overview/OverviewScreen.tsx").then((m) => m.OverviewScreen),
  "admin/Search": () => import("../../../src/ss/search/Search.tsx").then((m) => m.SearchScreen),
`;

test("parseRegistry reads both entry shapes: key, file stem, folder and component", () => {
  assert.deepEqual(parseRegistry(PHASE1), [
    {
      key: "admin/Home",
      file: "Home",
      dir: "desktop/src/ss/screens",
      component: "HomeScreen",
    },
    {
      key: "admin/SignInSent",
      file: "SignIn",
      dir: "desktop/src/ss/screens",
      component: "SignInScreen",
    },
  ]);
  assert.deepEqual(
    parseRegistry(PHASE6, "desktop/tests/visual/p6/a.screens.ts"),
    [
      {
        key: "admin/Agent",
        file: "OverviewScreen",
        dir: "desktop/src/ss/agents/overview",
        component: "OverviewScreen",
        from: "desktop/tests/visual/p6/a.screens.ts",
      },
      {
        key: "admin/Search",
        file: "Search",
        dir: "desktop/src/ss/search",
        component: "SearchScreen",
        from: "desktop/tests/visual/p6/a.screens.ts",
      },
    ],
  );
});

test("duplicateKeys names a key written in two sources", () => {
  const a = parseRegistry(PHASE1, "screens.ts");
  const b = parseRegistry(
    '  "admin/Home": () => import("../../../src/ss/agents/Home.tsx").then((m) => m.HomeScreen),',
    "p6/x.screens.ts",
  );
  assert.deepEqual(duplicateKeys([...a, ...b]), [
    ["admin/Home", ["screens.ts", "p6/x.screens.ts"]],
  ]);
  assert.deepEqual(duplicateKeys(a), []);
});

// A throwaway repo root, so the rules can be shown to fail on a Phase 6 screen without touching the real tree.
const roots = [];
function repoWith(files) {
  const root = mkdtempSync(path.join(tmpdir(), "ss-registry-"));
  roots.push(root);
  for (const [name, text] of Object.entries(files)) {
    const file = path.join(root, name);
    mkdirSync(path.dirname(file), { recursive: true });
    writeFileSync(file, text);
  }
  return root;
}
afterEach(() => {
  for (const r of roots.splice(0)) rmSync(r, { recursive: true, force: true });
});

const entry = (dir, file, component) => ({
  key: "admin/Thing",
  file,
  dir,
  component,
});
const DIR = "desktop/src/ss/agents/thing";
const GOOD = `import { t } from "@signal-story/i18n";
export function ThingScreen() {
  return <div style={{ color: "var(--ss-color-ink)" }}>{t("x")}</div>;
}
`;

test("a clean Phase 6 screen with its view model passes", () => {
  const root = repoWith({
    [`${DIR}/ThingScreen.tsx`]: GOOD,
    [`${DIR}/ThingScreen.vm.ts`]: "export type ThingVm = { a: 1 };\n",
  });
  assert.deepEqual(
    checkRegisteredScreens([entry(DIR, "ThingScreen", "ThingScreen")], root),
    [],
  );
});

test("a Phase 6 screen with a literal colour fails", () => {
  const root = repoWith({
    [`${DIR}/ThingScreen.tsx`]: GOOD.replace("var(--ss-color-ink)", "#8E1B1B"),
    [`${DIR}/ThingScreen.vm.ts`]: "export type ThingVm = { a: 1 };\n",
  });
  const problems = checkRegisteredScreens(
    [entry(DIR, "ThingScreen", "ThingScreen")],
    root,
  );
  assert.equal(problems.length, 1, problems.join("\n"));
  assert.match(problems[0], /ThingScreen\.tsx:3 .*colour/i);
});

test("a Phase 6 screen with className fails", () => {
  const root = repoWith({
    [`${DIR}/ThingScreen.tsx`]: GOOD.replace("<div ", '<div className="p-4" '),
    [`${DIR}/ThingScreen.vm.ts`]: "export type ThingVm = { a: 1 };\n",
  });
  const problems = checkRegisteredScreens(
    [entry(DIR, "ThingScreen", "ThingScreen")],
    root,
  );
  assert.ok(
    problems.some((p) => /class/i.test(p)),
    problems.join("\n"),
  );
});

test("a literal colour in a helper file the screen imports fails too", () => {
  const root = repoWith({
    [`${DIR}/ThingScreen.tsx`]: `import { Row } from "./Row.tsx";\nexport function ThingScreen() { return <Row />; }\n`,
    [`${DIR}/Row.tsx`]: `export function Row() { return <div style={{ background: "white" }} />; }\n`,
    [`${DIR}/ThingScreen.vm.ts`]: "export type ThingVm = { a: 1 };\n",
  });
  const problems = checkRegisteredScreens(
    [entry(DIR, "ThingScreen", "ThingScreen")],
    root,
  );
  assert.ok(
    problems.some((p) => p.includes("Row.tsx")),
    problems.join("\n"),
  );
});

test("a Signal Story import fails", () => {
  const root = repoWith({
    [`${DIR}/ThingScreen.tsx`]: `import { Button } from "@/shared/ui/button";\nexport function ThingScreen() { return <Button />; }\n`,
    [`${DIR}/ThingScreen.vm.ts`]: "export type ThingVm = { a: 1 };\n",
  });
  assert.ok(
    checkRegisteredScreens([entry(DIR, "ThingScreen", "ThingScreen")], root)
      .length > 0,
  );
});

test("an em-dash fails", () => {
  const root = repoWith({
    [`${DIR}/ThingScreen.tsx`]: `${GOOD}// a ${String.fromCodePoint(0x2014)} b\n`,
    [`${DIR}/ThingScreen.vm.ts`]: "export type ThingVm = { a: 1 };\n",
  });
  const problems = checkRegisteredScreens(
    [entry(DIR, "ThingScreen", "ThingScreen")],
    root,
  );
  assert.ok(
    problems.some((p) => /em-dash/.test(p)),
    problems.join("\n"),
  );
});

test("a missing view model file fails, and X.vm.ts is accepted for a file named XScreen", () => {
  const without = repoWith({ [`${DIR}/ThingScreen.tsx`]: GOOD });
  assert.match(
    checkRegisteredScreens(
      [entry(DIR, "ThingScreen", "ThingScreen")],
      without,
    ).join("\n"),
    /missing .*ThingScreen\.vm\.ts/,
  );
  const withShort = repoWith({
    [`${DIR}/ThingScreen.tsx`]: GOOD,
    [`${DIR}/Thing.vm.ts`]: "export type ThingVm = { a: 1 };\n",
  });
  assert.deepEqual(
    checkRegisteredScreens(
      [entry(DIR, "ThingScreen", "ThingScreen")],
      withShort,
    ),
    [],
  );
});

test("a screen file that does not export its named component fails", () => {
  const root = repoWith({
    [`${DIR}/ThingScreen.tsx`]: GOOD.replace("ThingScreen", "Other"),
    [`${DIR}/ThingScreen.vm.ts`]: "export type ThingVm = { a: 1 };\n",
  });
  assert.match(
    checkRegisteredScreens(
      [entry(DIR, "ThingScreen", "ThingScreen")],
      root,
    ).join("\n"),
    /does not export ThingScreen/,
  );
});

test("a missing screen file fails", () => {
  const root = repoWith({});
  assert.match(
    checkRegisteredScreens(
      [entry(DIR, "ThingScreen", "ThingScreen")],
      root,
    ).join("\n"),
    /missing desktop\/src\/ss\/agents\/thing\/ThingScreen\.tsx/,
  );
});

test("a Phase 6 screen may import the shared parts one folder up, and nothing else outside its folder", () => {
  const withImport = (spec) =>
    repoWith({
      [`${DIR}/ThingScreen.tsx`]: `import { X } from "${spec}";\n${GOOD}`,
      [`${DIR}/ThingScreen.vm.ts`]: "export type ThingVm = { a: 1 };\n",
      "desktop/src/ss/agents/AgentFrame.tsx": "export const X = 1;\n",
      "desktop/src/ss/browser/BrowserTabs.tsx": "export const X = 1;\n",
      "desktop/src/ss/agents/data/load.ts": "export const X = 1;\n",
      "desktop/src/ss/harness/screens.ts": "export const X = 1;\n",
      "desktop/src/features/foo.ts": "export const X = 1;\n",
    });
  const check = (root) =>
    checkRegisteredScreens([entry(DIR, "ThingScreen", "ThingScreen")], root);
  assert.deepEqual(check(withImport("../AgentFrame.tsx")), []);
  assert.deepEqual(check(withImport("../../browser/BrowserTabs.tsx")), []);
  for (const spec of [
    "../data/load.ts",
    "../../harness/screens.ts",
    "../../../features/foo.ts",
  ]) {
    assert.ok(
      check(withImport(spec)).some((p) => /imports/.test(p)),
      `${spec} must be refused`,
    );
  }
});

test("a shared part a screen imports is scanned too (a colour in ../AgentFrame.tsx fails the screen)", () => {
  const root = repoWith({
    [`${DIR}/ThingScreen.tsx`]: `import { X } from "../AgentFrame.tsx";\n${GOOD}`,
    [`${DIR}/ThingScreen.vm.ts`]: "export type ThingVm = { a: 1 };\n",
    "desktop/src/ss/agents/AgentFrame.tsx":
      'export const X = <div style={{ color: "#fff" }} />;\n',
  });
  const problems = checkRegisteredScreens(
    [entry(DIR, "ThingScreen", "ThingScreen")],
    root,
  );
  assert.ok(
    problems.some((p) => p.includes("agents/AgentFrame.tsx")),
    problems.join("\n"),
  );
});
