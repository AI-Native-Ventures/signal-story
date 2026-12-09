// `pnpm -C packages/ui test:visual [--changed | --story-files a.stories.tsx,b.stories.tsx [--require-tests]] [playwright args]`
//
// Runs the visual and focus specs against the gallery. With `--changed`, only stories whose story file
// or imported component files differ from the base ref run (see changed-stories.mjs). If the base ref is
// not available, every story runs and one line says why. `--story-files` runs exactly the named story files
// (what CI passes to every shard). Playwright's own `--shard=i/N` passes straight through in every mode.
//
// CI shards the run. The `changes` job runs `test-visual.mjs --plan` ONCE and gives every shard job its answer:
// how many shards and which story files. A shard must not work that out itself: each would fetch develop at its
// own moment, and if develop moved in between, two shards could pick different stories and leave a gap.
//
// "No tests found" is a failure, except for a `--changed` run that was narrowed to a selection of story
// files (those may legitimately hold no testable story). A full run with zero tests means story discovery
// is broken and must not go green. `--require-tests` takes that exception away from a narrowed run: the CI smoke
// step names one file that must always hold tests, so a renamed or emptied file fails there instead of passing empty.
// Playwright alone cannot say that: the story-independent specs (loading.spec.ts "measuring", the modal specs) always
// run, so a narrowed run never has zero tests. With the flag the script lists the run first and fails when no
// per-story visual comparison (visual.spec.ts) came from the named files.
import { execFileSync, spawnSync } from "node:child_process";
import { realpathSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { clearProofDir, proofDirFromEnv } from "../../../tools/pixel/proof-capture.mjs";
import { selectStories } from "./changed-stories.mjs";

const uiDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

const defaultGit = (cwd, ...a) =>
  execFileSync("git", a, { cwd, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });

/** How many shards a full run is split into. Chosen from the measurement in the CI workflow. */
export const MAX_SHARDS = 4;

/**
 * How many per-story visual comparisons a `playwright test --list --reporter=json` output holds. Those exist once per
 * story with a board ref in the selected story files, so zero means the named files hold nothing to compare.
 * @param {string} listJson
 */
export function countStoryTests(listJson) {
  const walk = (suite) =>
    (suite.specs ?? []).filter((spec) => spec.file.endsWith("visual.spec.ts")).length +
    (suite.suites ?? []).reduce((sum, child) => sum + walk(child), 0);
  return walk(JSON.parse(listJson));
}

/** `--name value` or `--name=value`: the value and the args without it. */
function takeOption(args, name) {
  const rest = [];
  let value;
  for (let i = 0; i < args.length; i++) {
    const a = args[i];
    if (a === name) {
      value = args[++i];
      if (value === undefined) throw new Error(`${name} needs a value`);
    } else if (a.startsWith(`${name}=`)) value = a.slice(name.length + 1);
    else rest.push(a);
  }
  return { value, rest };
}

function changedFiles(git, root, baseRef) {
  // Two-dot tree compare against the base: no merge base needed, so a shallow clone is enough.
  const tracked = git(root, "diff", "--name-only", baseRef).split("\n");
  const untracked = git(root, "ls-files", "--others", "--exclude-standard").split("\n");
  return [...tracked, ...untracked].filter(Boolean).map((f) => f.replaceAll("\\", "/"));
}

/**
 * Decide what to run. Pure apart from the injected `git` and `select`, so the branches can be tested.
 * @param {{ args: string[], env: Record<string, string | undefined>, git?: Function, select?: Function }} input
 * @returns {{ run: false, code: number, message: string } | { run: true, message?: string, env: object, args: string[] }}
 */
export function planRun({ args, env, git = defaultGit, select = selectStories }) {
  const changedMode = args.includes("--changed");
  const requireTests = args.includes("--require-tests");
  const { value: explicitFiles, rest } = takeOption(args, "--story-files");
  const passthrough = rest.filter((a) => a !== "--changed" && a !== "--require-tests");
  // A narrowed run may hold no test, unless the caller asked for at least one.
  const narrowedArgs = requireTests ? ["test", ...passthrough] : ["test", "--pass-with-no-tests", ...passthrough];
  const baseRef = env.VISUAL_BASE_REF || "origin/develop";
  const childEnv = { ...env };
  delete childEnv.SS_STORY_FILES;
  const full = (message) => ({
    run: true,
    message,
    env: childEnv,
    args: ["test", ...passthrough],
  });

  if (explicitFiles !== undefined) {
    if (changedMode) throw new Error("--story-files and --changed cannot be combined");
    const files = explicitFiles.split(",").filter(Boolean);
    if (files.length === 0) throw new Error("--story-files needs at least one story file name");
    // Named files, like a narrowed --changed run: one of them may hold no story with a ref.
    return {
      run: true,
      requireTests,
      message: `visual: ${files.join(", ")} (story files named on the command line)`,
      env: { ...childEnv, SS_STORY_FILES: files.join(",") },
      args: narrowedArgs,
    };
  }
  if (!changedMode) return full(undefined);

  let root;
  let files;
  try {
    root = git(uiDir, "rev-parse", "--show-toplevel").trim();
    git(root, "rev-parse", "--verify", "--quiet", `${baseRef}^{commit}`);
    if (env.GITHUB_EVENT_NAME === "push") return full("visual: push build, running every story");
    files = changedFiles(git, root, baseRef);
  } catch {
    return full(`visual: base ref ${baseRef} is not available, running every story`);
  }

  const pick = select(files, root);
  // A run-everything pick never exits early: with no stories at all Playwright must fail.
  if (pick.all) return full(`visual: every story (${pick.reason})`);
  if (pick.files.length === 0) {
    return { run: false, code: 0, message: `visual: no story affected by changes against ${baseRef}, nothing to run` };
  }
  // Narrowed run: a selected story file may hold no story with a ref, so zero tests is allowed here.
  return {
    run: true,
    requireTests,
    message: `visual: ${pick.files.join(", ")} (${pick.reason})`,
    env: { ...childEnv, SS_STORY_FILES: pick.files.join(",") },
    args: narrowedArgs,
  };
}

/**
 * How CI splits a plan: one shard per selected story file, at most MAX_SHARDS, so a small change does not pay for
 * four job start-ups. A full run (every story, no narrowing) always uses MAX_SHARDS. Nothing to run is no shard.
 * @param {ReturnType<typeof planRun>} plan
 * @returns {{ shards: number[], storyFiles: string, message: string }}
 */
export function planShards(plan, max = MAX_SHARDS) {
  if (!plan.run) return { shards: [], storyFiles: "", message: plan.message ?? "" };
  const storyFiles = plan.env.SS_STORY_FILES ?? "";
  const count = storyFiles ? storyFiles.split(",").length : max;
  const total = Math.max(1, Math.min(max, count));
  return { shards: Array.from({ length: total }, (_, i) => i + 1), storyFiles, message: plan.message ?? "" };
}

/** `--plan`: the `--changed` decision as `key=value` lines for $GITHUB_OUTPUT (the message goes to stderr). */
function printPlan(args) {
  const plan = planRun({ args: [...args.filter((a) => a !== "--plan"), "--changed"], env: process.env });
  const { shards, storyFiles, message } = planShards(plan);
  if (message) console.error(message);
  console.log(`shards=${JSON.stringify(shards)}`);
  console.log(`story_files=${storyFiles}`);
}

/**
 * Opt-in proof capture (SS_PROOF_DIR): resolves the dir ONCE, against the caller's cwd, empties it of the files a capture
 * run makes (so a rerun never mixes two runs) and returns the env for the Playwright child with the absolute path. The child
 * runs in packages/ui, so a relative path left in its env would point somewhere other than the dir that was just cleared.
 * With the variable unset or empty the env is returned as it is and nothing is touched.
 */
export function prepareProofEnv(env, clear = clearProofDir) {
  const proofDir = proofDirFromEnv(env);
  if (!proofDir) return env;
  clear(proofDir);
  return { ...env, SS_PROOF_DIR: proofDir };
}

function main() {
  const argv = process.argv.slice(2);
  if (argv.includes("--plan")) return printPlan(argv);
  const plan = planRun({ args: argv, env: process.env });
  if (plan.message) console.log(plan.message);
  if (!plan.run) process.exit(plan.code);
  const env = prepareProofEnv(plan.env);
  const cli = createRequire(import.meta.url).resolve("@playwright/test/cli");
  if (plan.requireTests) {
    const list = spawnSync(process.execPath, [cli, "test", "--list", "--reporter=json"], { cwd: uiDir, env, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
    if (list.status !== 0) {
      console.error(list.stderr || list.stdout);
      process.exit(list.status ?? 1);
    }
    if (countStoryTests(list.stdout) === 0) {
      console.error(`visual: --require-tests, but no story comparison comes from ${plan.env.SS_STORY_FILES}. Was the story file renamed or emptied?`);
      process.exit(1);
    }
  }
  const run = spawnSync(process.execPath, [cli, ...plan.args], { cwd: uiDir, env, stdio: "inherit" });
  process.exit(run.status ?? 1);
}

// import.meta.url is the real path (symlinks resolved), argv[1] is as typed: compare real paths, or a run through a
// symlinked directory (macOS /var, a linked checkout) would do nothing and exit 0 with no output.
if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) main();
