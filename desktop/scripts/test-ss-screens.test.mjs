import assert from "node:assert/strict";
import { test } from "node:test";
import { loadRegistry, parseRegistry, planRun } from "./test-ss-screens.mjs";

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
  const dir = "desktop/src/ss/screens";
  assert.deepEqual(registry, [
    { key: "admin/Home", file: "Home", dir, component: "HomeScreen" },
    { key: "admin/SignIn", file: "SignIn", dir, component: "SignInScreen" },
    { key: "admin/SignInSent", file: "SignIn", dir, component: "SignInScreen" },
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

test("--changed maps a behaviour spec beside a screen to that screen's entries", () => {
  const plan = planRun({
    ...base,
    args: ["--changed"],
    git: diff(["desktop/src/ss/screens/SignIn.spec.ts"]),
  });
  assert.equal(plan.env.SS_SCREENS, "admin/SignIn,admin/SignInSent");
});

test("--changed runs everything when the library, the harness or the checker changed", () => {
  const everything = [
    "packages/ui/src/buttons/Button.tsx",
    "packages/i18n/locales/en.json",
    "desktop/src/ss/harness/main.tsx",
    "tools/pixel/compare.mjs",
    "desktop/src/ss/screens/shared.ts",
    "desktop/tests/visual/ss-screen-checks.ts",
    "desktop/tests/visual/ss-harness.browser.spec.ts",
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

// A crop screen has its own key but draws part of another board (REF_SELECTORS[key].board).
const CROPS = [
  {
    key: "admin/AgentsControlBanner",
    file: "TestMode",
    dir: "desktop/src/ss/screens",
    board: "admin/AgentsControl",
  },
  {
    key: "admin/AgentsControlTestMode",
    file: "TestMode",
    dir: "desktop/src/ss/screens",
    board: "admin/AgentsControl",
  },
  {
    key: "admin/Home",
    file: "Home",
    dir: "desktop/src/ss/screens",
    board: "admin/Home",
  },
];

test("--changed maps a changed board to every key that crops it", () => {
  const plan = planRun({
    env: {},
    registry: CROPS,
    args: ["--changed"],
    git: diff(["ui-refs/html/admin/AgentsControl.html"]),
  });
  assert.equal(plan.run, true);
  assert.equal(
    plan.env.SS_SCREENS,
    "admin/AgentsControlBanner,admin/AgentsControlTestMode",
  );
});

test("loadRegistry gives the real registry's crop keys their board (from REF_SELECTORS)", async () => {
  const real = await loadRegistry();
  const banner = real.find((e) => e.key === "admin/AgentsControlBanner");
  assert.equal(banner?.board, "admin/AgentsControl");
  const signIn = real.find((e) => e.key === "admin/SignIn");
  assert.equal(signIn?.board, "admin/SignIn");
});

// Phase 6 screens live outside screens/, one folder per area, and are registered in p6/*.screens.ts. The registry the plan
// reads comes from those files (readRegistry), so the folders are never listed here.
const P6 = parseRegistry(
  [
    '"admin/Agent": () => import("../../../src/ss/agents/overview/OverviewScreen.tsx").then((m) => m.OverviewScreen),',
    '"admin/AgentTools": () => import("../../../src/ss/agents/tools/ToolsScreen.tsx").then((m) => m.ToolsScreen),',
    '"admin/Browser": () => import("../../../src/ss/browser/now/NowScreen.tsx").then((m) => m.NowScreen),',
  ].join("\n"),
  "desktop/tests/visual/p6/agents.screens.ts",
).concat(
  parseRegistry(
    '"admin/Channels": () => import("../../../src/ss/channels/Channels.tsx").then((m) => m.ChannelsScreen),',
    "desktop/tests/visual/p6/channels.screens.ts",
  ),
  parseRegistry(
    '"admin/Needs": () => import("../../../src/ss/needs/Needs.tsx").then((m) => m.NeedsScreen),',
    "desktop/tests/visual/p6/needs.screens.ts",
  ),
  parseRegistry(
    '"admin/SettingsRules": () => import("../../../src/ss/settings/rules/SettingsRules.tsx").then((m) => m.SettingsRulesScreen),',
    "desktop/tests/visual/p6/settings.screens.ts",
  ),
  parseRegistry(
    '"admin/Search": () => import("../../../src/ss/search/Search.tsx").then((m) => m.SearchScreen),',
    "desktop/tests/visual/p6/search.screens.ts",
  ),
);
const both = [...registry, ...P6];
const changed = (...files) =>
  planRun({ ...base, registry: both, args: ["--changed"], git: diff(files) });
const picked = (plan) => plan.env.SS_SCREENS;

test("--changed selects a Phase 6 screen from any file under its area, with no folder list", () => {
  assert.equal(
    picked(changed("desktop/src/ss/channels/Channels.tsx")),
    "admin/Channels",
  );
  assert.equal(
    picked(changed("desktop/src/ss/needs/NeedsRow.tsx")),
    "admin/Needs",
  );
  assert.equal(
    picked(changed("desktop/src/ss/settings/rules/SettingsRules.vm.ts")),
    "admin/SettingsRules",
  );
  assert.equal(
    picked(changed("desktop/src/ss/search/Search.tsx")),
    "admin/Search",
  );
});

test("--changed: a shared part in agents/ or browser/ selects every screen of that area and no other", () => {
  assert.equal(
    picked(changed("desktop/src/ss/agents/AgentFrame.tsx")),
    "admin/Agent,admin/AgentTools",
  );
  assert.equal(
    picked(changed("desktop/src/ss/browser/BrowserTabs.tsx")),
    "admin/Browser",
  );
});

test("--changed: a Phase 6 fixture or board selects that screen alone", () => {
  assert.equal(
    picked(changed("ui-refs/fixtures/admin/AgentTools.json")),
    "admin/AgentTools",
  );
  assert.equal(picked(changed("ui-refs/html/admin/Needs.html")), "admin/Needs");
});

test("--changed: the p6 file that registers a screen selects the screens it writes", () => {
  assert.equal(
    picked(changed("desktop/tests/visual/p6/agents.screens.ts")),
    "admin/Agent,admin/AgentTools,admin/Browser",
  );
});

test("--changed: a change to the merge itself runs every screen", () => {
  const plan = changed("desktop/tests/visual/screens.p6.ts");
  assert.equal(plan.run, true);
  assert.equal(picked(plan), undefined);
});

test("--changed: a change in screens/ still matches by stem and a Phase 6 stem does not leak into it", () => {
  assert.equal(
    picked(changed("desktop/src/ss/screens/SignIn.tsx")),
    "admin/SignIn,admin/SignInSent",
  );
  // A file in screens/ that no screens/ entry loads is shared, even if a Phase 6 entry has the same stem.
  const shared = changed("desktop/src/ss/screens/Search.tsx");
  assert.equal(picked(shared), undefined);
  assert.equal(shared.run, true);
});

test("--changed: an unrelated change runs nothing", () => {
  const plan = changed("docs/readme.md", "desktop/src/features/foo.ts");
  assert.equal(plan.run, false);
});
