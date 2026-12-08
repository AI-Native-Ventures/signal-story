import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { MAX_SHARDS, planRun, planShards } from "../scripts/test-visual.mjs";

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

test("--story-files runs exactly those files, allows zero tests, and passes --shard through", () => {
  const plan = planRun({
    args: ["--story-files", "buttons.stories.tsx,lists.stories.tsx", "--shard=2/4"],
    env: { SS_STORY_FILES: "stale.stories.tsx" },
    git: fakeGit(),
  });
  assert.equal(plan.run, true);
  assert.equal(plan.env.SS_STORY_FILES, "buttons.stories.tsx,lists.stories.tsx");
  assert.deepEqual(plan.args, ["test", "--pass-with-no-tests", "--shard=2/4"]);
});

test("--story-files with --changed, with nothing, or with no value is refused", () => {
  assert.throws(() => planRun({ args: ["--changed", "--story-files=a.stories.tsx"], env: {}, git: fakeGit() }), /cannot be combined/);
  assert.throws(() => planRun({ args: ["--story-files="], env: {}, git: fakeGit() }), /at least one/);
  assert.throws(() => planRun({ args: ["--story-files"], env: {}, git: fakeGit() }), /needs a value/);
});

test("--shard passes through a full run and a --changed run unchanged", () => {
  const full = planRun({ args: ["--shard=3/4"], env: {}, git: fakeGit() });
  assert.deepEqual(full.args, ["test", "--shard=3/4"]);
  const narrowed = planRun({
    args: ["--changed", "--shard=1/2"],
    env: {},
    git: fakeGit({ files: ["packages/ui/src/icons/paths.ts"] }),
    select: pickOf({ files: ["icons.stories.tsx"] }),
  });
  assert.deepEqual(narrowed.args, ["test", "--pass-with-no-tests", "--shard=1/2"]);
});

test("a full run is MAX_SHARDS shards and names no story files", () => {
  const plan = planRun({ args: ["--changed"], env: { GITHUB_EVENT_NAME: "push" }, git: fakeGit() });
  const shards = planShards(plan);
  assert.deepEqual(shards.shards, Array.from({ length: MAX_SHARDS }, (_, i) => i + 1));
  assert.equal(shards.storyFiles, "");
});

test("a narrowed run gets one shard per story file, at most MAX_SHARDS, and nothing to run gets none", () => {
  const narrowed = (files) =>
    planShards(planRun({ args: ["--changed"], env: {}, git: fakeGit({ files: ["x"] }), select: pickOf({ files }) }));
  assert.deepEqual(narrowed(["a.stories.tsx"]).shards, [1]);
  assert.deepEqual(narrowed(["a.stories.tsx", "b.stories.tsx"]).shards, [1, 2]);
  assert.equal(narrowed(Array.from({ length: 7 }, (_, i) => `s${i}.stories.tsx`)).shards.length, MAX_SHARDS);
  assert.equal(narrowed(["a.stories.tsx", "b.stories.tsx"]).storyFiles, "a.stories.tsx,b.stories.tsx");
  assert.deepEqual(narrowed([]).shards, []);
});

test("a missing base ref plans every story in MAX_SHARDS shards", () => {
  const plan = planShards(planRun({ args: ["--changed"], env: {}, git: fakeGit({ base: false }) }));
  assert.equal(plan.shards.length, MAX_SHARDS);
  assert.equal(plan.storyFiles, "");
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
