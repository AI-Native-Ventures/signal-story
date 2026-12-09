import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { appendFileSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { MAX_SHARDS, countStoryTests, planRun, planShards, prepareProofEnv } from "../scripts/test-visual.mjs";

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

test("--require-tests keeps a named story file from passing with zero tests, and is not handed to Playwright", () => {
  const plain = planRun({ args: ["--story-files", "icons.stories.tsx"], env: {}, git: fakeGit() });
  assert.deepEqual(plain.args, ["test", "--pass-with-no-tests"]);
  const strict = planRun({ args: ["--story-files", "icons.stories.tsx", "--require-tests", "--shard=1/2"], env: {}, git: fakeGit() });
  assert.equal(strict.run, true);
  assert.equal(strict.env.SS_STORY_FILES, "icons.stories.tsx");
  assert.deepEqual(strict.args, ["test", "--shard=1/2"]);
  assert.equal(strict.requireTests, true);
  assert.equal(plain.requireTests, false);
  // The same flag on a --changed run that narrowed to story files.
  const changed = planRun({
    args: ["--changed", "--require-tests"],
    env: {},
    git: fakeGit({ files: ["packages/ui/src/icons/paths.ts"] }),
    select: pickOf({ files: ["icons.stories.tsx"] }),
  });
  assert.deepEqual(changed.args, ["test"]);
});

test("countStoryTests counts the visual comparisons in a --list json and nothing else", () => {
  const spec = (file) => ({ file, specs: [{ file, title: "t" }] });
  const list = JSON.stringify({ suites: [spec("test/visual.spec.ts"), { file: "x", suites: [spec("test/visual.spec.ts")], specs: [] }, spec("test/loading.spec.ts")] });
  assert.equal(countStoryTests(list), 2);
  assert.equal(countStoryTests(JSON.stringify({ suites: [spec("test/loading.spec.ts")] })), 0);
});

test("a real --require-tests run fails for a story file that holds no story, and passes for one that does", () => {
  const run = (file, ...extra) =>
    spawnSync(process.execPath, [path.join(uiDir, "scripts", "test-visual.mjs"), "--story-files", file, "--require-tests", "--list", ...extra], {
      cwd: uiDir,
      encoding: "utf8",
      env: { ...process.env, SS_GALLERY_PORT: process.env.SS_GALLERY_PORT ?? "5791" },
    });
  const missing = run("renamed.stories.tsx");
  assert.equal(missing.status, 1, missing.stdout + missing.stderr);
  assert.match(missing.stderr, /no story comparison comes from renamed\.stories\.tsx/);
  const present = run("icons.stories.tsx");
  assert.equal(present.status, 0, present.stdout + present.stderr);
});

test("the CI smoke step runs the narrowed icons run with --require-tests", () => {
  const ci = readFileSync(path.join(uiDir, "..", "..", ".github", "workflows", "ci.yml"), "utf8");
  const step = /- name: Narrowed run smoke test\n(?:(?: {8}.*)\n)+/.exec(ci);
  assert.ok(step, "the smoke step is in ci.yml");
  assert.match(step[0], /test:visual --story-files icons\.stories\.tsx --require-tests/);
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

// `--plan` is what the `changes` job appends to $GITHUB_OUTPUT. These tests run it as a child process, the way the
// workflow does, because the workflow depends on the exact lines, on the message staying off stdout, and on a
// non-zero exit (with nothing on stdout) when planning throws: a green plan step with empty output would skip
// every visual test.
const SCRIPT = path.join(uiDir, "scripts", "test-visual.mjs");

function runPlan(cwdScript, args, env) {
  const childEnv = { ...process.env, GITHUB_EVENT_NAME: "pull_request", ...env };
  delete childEnv.SS_STORY_FILES;
  return spawnSync(process.execPath, [cwdScript, "--plan", ...args], { encoding: "utf8", env: childEnv, timeout: 60_000 });
}

/** The two lines the workflow reads: `shards=<json list>` and `story_files=<csv>`, and nothing else on stdout. */
function parsePlan(run) {
  assert.equal(run.status, 0, `plan exited ${run.status}\n${run.stderr}`);
  const lines = run.stdout.split("\n");
  assert.equal(lines.pop(), "", "stdout ends with a newline");
  assert.equal(lines.length, 2, `stdout is exactly two lines, got: ${JSON.stringify(run.stdout)}`);
  assert.match(lines[0], /^shards=\[[0-9,]*\]$/);
  assert.match(lines[1], /^story_files=[^\n]*$/);
  return { shards: JSON.parse(lines[0].slice("shards=".length)), storyFiles: lines[1].slice("story_files=".length) };
}

// A scratch git repo with the script copied in under packages/ui/scripts and three story files, so the real
// selection (git diff and the import scan) runs without depending on this checkout's history.
function scratchRepo() {
  const root = mkdtempSync(path.join(tmpdir(), "plan-"));
  const git = (...a) => execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.invalid", ...a], { cwd: root, stdio: "pipe" });
  mkdirSync(path.join(root, "packages", "ui", "scripts"), { recursive: true });
  mkdirSync(path.join(root, "packages", "ui", "gallery", "stories"), { recursive: true });
  for (const f of ["test-visual.mjs", "changed-stories.mjs"]) {
    copyFileSync(path.join(uiDir, "scripts", f), path.join(root, "packages", "ui", "scripts", f));
  }
  // The script imports the opt-in proof capture helpers from tools/pixel (see SS_PROOF_DIR).
  mkdirSync(path.join(root, "tools", "pixel"), { recursive: true });
  copyFileSync(path.join(uiDir, "..", "..", "tools", "pixel", "proof-capture.mjs"), path.join(root, "tools", "pixel", "proof-capture.mjs"));
  for (const s of ["alpha", "beta", "gamma"]) {
    writeFileSync(path.join(root, "packages", "ui", "gallery", "stories", `${s}.stories.tsx`), "export const stories = [];\n");
  }
  git("init", "-q");
  git("add", "-A");
  git("commit", "-q", "-m", "base");
  const touch = (s) => appendFileSync(path.join(root, "packages", "ui", "gallery", "stories", `${s}.stories.tsx`), "// changed\n");
  return { root, script: path.join(root, "packages", "ui", "scripts", "test-visual.mjs"), touch };
}

test("--plan on a full run prints the two output lines, with the reason on stderr only", () => {
  const run = runPlan(SCRIPT, [], { VISUAL_BASE_REF: "no-such-ref/zz" });
  const plan = parsePlan(run);
  assert.deepEqual(plan.shards, Array.from({ length: MAX_SHARDS }, (_, i) => i + 1));
  assert.equal(plan.storyFiles, "");
  assert.match(run.stderr, /not available, running every story/);
  assert.equal(run.stdout.includes("running every story"), false);
});

test("--plan on a narrowed run names the story files and one shard each", () => {
  const repo = scratchRepo();
  try {
    repo.touch("alpha");
    repo.touch("gamma");
    const run = runPlan(repo.script, [], { VISUAL_BASE_REF: "HEAD" });
    const plan = parsePlan(run);
    assert.deepEqual(plan.shards, [1, 2]);
    assert.equal(plan.storyFiles, "alpha.stories.tsx,gamma.stories.tsx");
    assert.match(run.stderr, /alpha\.stories\.tsx, gamma\.stories\.tsx/);
  } finally {
    rmSync(repo.root, { recursive: true, force: true });
  }
});

test("--plan with no affected story prints an empty list, not nothing", () => {
  const repo = scratchRepo();
  try {
    const run = runPlan(repo.script, [], { VISUAL_BASE_REF: "HEAD" });
    const plan = parsePlan(run);
    assert.deepEqual(plan.shards, []);
    assert.equal(plan.storyFiles, "");
    assert.match(run.stderr, /nothing to run/);
  } finally {
    rmSync(repo.root, { recursive: true, force: true });
  }
});

test("--plan that throws exits non-zero with nothing on stdout", () => {
  // --story-files cannot be combined with the --changed that --plan adds: planRun throws, uncaught.
  const run = runPlan(SCRIPT, ["--story-files=alpha.stories.tsx"], { VISUAL_BASE_REF: "HEAD" });
  assert.notEqual(run.status, 0);
  assert.equal(run.stdout, "", "a failed plan must not write output lines");
  assert.match(run.stderr, /cannot be combined/);
});

test("--plan with a script that cannot load its import exits non-zero with nothing on stdout", () => {
  // The crash shape the review reproduced: the script alone in a directory, so changed-stories.mjs is missing.
  const dir = mkdtempSync(path.join(tmpdir(), "plan-alone-"));
  try {
    copyFileSync(SCRIPT, path.join(dir, "test-visual.mjs"));
    const run = runPlan(path.join(dir, "test-visual.mjs"), [], {});
    assert.notEqual(run.status, 0);
    assert.equal(run.stdout, "");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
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

test("prepareProofEnv resolves a relative SS_PROOF_DIR once and clears that same absolute dir", () => {
  const cleared = [];
  const env = prepareProofEnv({ SS_PROOF_DIR: "rel/proof", KEEP: "1" }, (dir) => cleared.push(dir));
  const abs = path.resolve("rel/proof");
  assert.deepEqual(cleared, [abs]);
  assert.equal(env.SS_PROOF_DIR, abs, "the child must get the dir that was cleared, not the relative path");
  assert.equal(env.KEEP, "1");
});

test("prepareProofEnv leaves the env alone and clears nothing when SS_PROOF_DIR is unset or empty", () => {
  for (const env of [{}, { SS_PROOF_DIR: "" }]) {
    let called = false;
    const out = prepareProofEnv(env, () => {
      called = true;
    });
    assert.equal(out, env);
    assert.equal(called, false);
  }
});

test("run from another directory with a relative SS_PROOF_DIR, the script clears and the child writes the same dir", () => {
  const cwd = mkdtempSync(path.join(tmpdir(), "proofrel-"));
  try {
    mkdirSync(path.join(cwd, "raw"));
    writeFileSync(path.join(cwd, "raw", "results.jsonl"), "old run\n");
    writeFileSync(path.join(cwd, "raw", "old.ref.png"), "x");
    writeFileSync(path.join(cwd, "raw", "keep.txt"), "x");
    // `--list` loads the specs (visual.spec.ts writes stories.json when SS_PROOF_DIR is set) and runs no test.
    const run = spawnSync(process.execPath, [SCRIPT, "--list"], {
      cwd,
      encoding: "utf8",
      env: { ...process.env, SS_PROOF_DIR: "raw", SS_STORY_FILES: "" },
      timeout: 120_000,
    });
    assert.equal(run.status, 0, `${run.stdout}\n${run.stderr}`);
    assert.deepEqual(readdirSync(path.join(cwd, "raw")).sort(), ["keep.txt", "stories.json"], "old files cleared, the new run wrote here");
    assert.equal(existsSync(path.join(uiDir, "raw")), false, "nothing was written under packages/ui");
  } finally {
    rmSync(cwd, { recursive: true, force: true });
  }
});
