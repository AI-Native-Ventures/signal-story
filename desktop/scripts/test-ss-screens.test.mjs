import assert from "node:assert/strict";
import { test } from "node:test";
import { parseRegistry, planRun } from "./test-ss-screens.mjs";

const SOURCE = `
export const SCREENS = {
  "admin/Home": () => import("../screens/Home.tsx").then((m) => m.HomeScreen),
  "admin/SignIn": () => import("../screens/SignIn.tsx").then((m) => m.SignInScreen),
  "admin/SignInSent": () => import("../screens/SignIn.tsx").then((m) => m.SignInScreen),
};
`;
const registry = parseRegistry(SOURCE);

/** A fake git: the toplevel, a base ref that exists, and a diff of the given files. */
const diff =
  (files) =>
  (_cwd, ...a) => {
    if (a[0] === "rev-parse" && a[1] === "--show-toplevel") return "/repo\n";
    if (a[0] === "rev-parse") return "ok\n";
    if (a[0] === "diff") return files.join("\n");
    if (a[0] === "ls-files") return "";
    throw new Error(`unexpected git ${a.join(" ")}`);
  };
const base = { env: {}, registry };

test("parseRegistry reads the key and the screen file from each one-line entry", () => {
  assert.deepEqual(registry, [
    { key: "admin/Home", file: "Home" },
    { key: "admin/SignIn", file: "SignIn" },
    { key: "admin/SignInSent", file: "SignIn" },
  ]);
});

test("a plain run runs everything and passes extra args (--grep) to Playwright", () => {
  const plan = planRun({ ...base, args: ["--grep", "SignIn"] });
  assert.equal(plan.run, true);
  assert.deepEqual(plan.args, [
    "test",
    "--config",
    "playwright.screens.config.ts",
    "--grep",
    "SignIn",
  ]);
  assert.equal(plan.env.SS_SCREENS, undefined);
});

test("--changed runs only the entries whose screen file changed", () => {
  const plan = planRun({
    ...base,
    args: ["--changed"],
    git: diff(["desktop/src/ss/screens/SignIn.tsx"]),
  });
  assert.equal(plan.run, true);
  assert.equal(plan.env.SS_SCREENS, "admin/SignIn,admin/SignInSent");
});

test("--changed picks an entry whose fixture or board changed", () => {
  const fixture = planRun({
    ...base,
    args: ["--changed"],
    git: diff(["ui-refs/fixtures/admin/Home.json"]),
  });
  assert.equal(fixture.env.SS_SCREENS, "admin/Home");
  const board = planRun({
    ...base,
    args: ["--changed"],
    git: diff(["ui-refs/html/admin/SignInSent.html"]),
  });
  assert.equal(board.env.SS_SCREENS, "admin/SignInSent");
});

test("--changed runs everything when the library, the harness or the checker changed", () => {
  const everything = [
    "packages/ui/src/buttons/Button.tsx",
    "packages/i18n/locales/en.json",
    "desktop/src/ss/harness/main.tsx",
    "tools/pixel/compare.mjs",
    "desktop/src/ss/screens/shared.ts",
  ];
  for (const file of everything) {
    const plan = planRun({ ...base, args: ["--changed"], git: diff([file]) });
    assert.equal(plan.run, true, file);
    assert.equal(plan.env.SS_SCREENS, undefined, file);
  }
});

test("--changed with nothing relevant runs nothing and exits 0", () => {
  const plan = planRun({
    ...base,
    args: ["--changed"],
    git: diff(["docs/readme.md"]),
  });
  assert.equal(plan.run, false);
  assert.equal(plan.code, 0);
});

test("--changed without a base ref runs everything", () => {
  const plan = planRun({
    ...base,
    args: ["--changed"],
    git: () => {
      throw new Error("no base");
    },
  });
  assert.equal(plan.run, true);
  assert.equal(plan.env.SS_SCREENS, undefined);
});

test("--changed runs every screen for a Phase 6 file the registry source cannot match to one entry", () => {
  for (const file of [
    "desktop/src/ss/agents/AgentFrame.tsx",
    "desktop/src/ss/browser/BrowserTabs.tsx",
    "desktop/tests/visual/p6/agents.screens.ts",
    "desktop/tests/visual/screens.p6.ts",
  ]) {
    const plan = planRun({ ...base, args: ["--changed"], git: diff([file]) });
    assert.equal(plan.run, true, file);
    assert.equal(plan.env.SS_SCREENS, undefined, `${file} runs every screen`);
  }
});
