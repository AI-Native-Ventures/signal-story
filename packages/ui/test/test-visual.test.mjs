import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { planRun } from "../scripts/test-visual.mjs";

const uiDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

// A git stand-in: `base` says whether the base ref resolves, `files` is the diff.
function fakeGit({ base = true, files = [] } = {}) {
  return (_cwd, ...a) => {
    if (a[0] === "rev-parse" && a.includes("--show-toplevel")) return "/repo\n";
    if (a[0] === "rev-parse") {
      if (!base) throw new Error("unknown revision");
      return "abc\n";
    }
    if (a[0] === "diff") return files.join("\n");
    return "";
  };
}
const pickOf = (over) => () => ({ all: false, reason: "story or component files changed", files: [], ...over });

test("without --changed everything runs and zero tests fails", () => {
  const plan = planRun({ args: [], env: {}, git: fakeGit() });
  assert.equal(plan.run, true);
  assert.deepEqual(plan.args, ["test"]);
  assert.equal(plan.env.SS_STORY_FILES, undefined);
});

test("a missing base ref runs every story and says why", () => {
  const plan = planRun({ args: ["--changed"], env: {}, git: fakeGit({ base: false }) });
  assert.equal(plan.run, true);
  assert.match(plan.message, /not available, running every story/);
  assert.equal(plan.args.includes("--pass-with-no-tests"), false);
  assert.equal(plan.env.SS_STORY_FILES, undefined);
});

test("a push build runs every story", () => {
  const plan = planRun({ args: ["--changed"], env: { GITHUB_EVENT_NAME: "push" }, git: fakeGit() });
  assert.equal(plan.run, true);
  assert.match(plan.message, /push build/);
  assert.equal(plan.args.includes("--pass-with-no-tests"), false);
});

test("an empty narrowed selection exits 0 without running", () => {
  const plan = planRun({ args: ["--changed"], env: {}, git: fakeGit({ files: ["README.md"] }), select: pickOf({}) });
  assert.equal(plan.run, false);
  assert.equal(plan.code, 0);
  assert.match(plan.message, /nothing to run/);
});

test("a narrowed selection runs those story files and allows zero tests", () => {
  const plan = planRun({
    args: ["--changed"],
    env: {},
    git: fakeGit({ files: ["packages/ui/src/icons/paths.ts"] }),
    select: pickOf({ files: ["icons.stories.tsx"] }),
  });
  assert.equal(plan.run, true);
  assert.equal(plan.env.SS_STORY_FILES, "icons.stories.tsx");
  assert.ok(plan.args.includes("--pass-with-no-tests"));
});

test("a run-everything pick, even with no story files, still runs so zero tests fails", () => {
  const plan = planRun({
    args: ["--changed"],
    env: {},
    git: fakeGit({ files: ["packages/ui/gallery/main.tsx"] }),
    select: pickOf({ all: true, files: [] }),
  });
  assert.equal(plan.run, true);
  assert.equal(plan.args.includes("--pass-with-no-tests"), false);
  assert.equal(plan.env.SS_STORY_FILES, undefined);
});

test("a full run that finds no tests fails (real run, nothing matches)", () => {
  const run = spawnSync(process.execPath, ["scripts/test-visual.mjs", "--grep", "zz-matches-no-test"], {
    cwd: uiDir,
    encoding: "utf8",
    env: { ...process.env, SS_STORY_FILES: "" },
    timeout: 60_000,
  });
  assert.notEqual(run.status, 0, `${run.stdout}\n${run.stderr}`);
});
