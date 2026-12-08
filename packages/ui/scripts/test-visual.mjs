// `pnpm -C packages/ui test:visual [--changed] [playwright args]`
//
// Runs the visual and focus specs against the gallery. With `--changed`, only stories whose story file
// or imported component files differ from the base ref run (see changed-stories.mjs). If the base ref is
// not available, every story runs and one line says why.
//
// "No tests found" is a failure, except for a `--changed` run that was narrowed to a selection of story
// files (those may legitimately hold no testable story). A full run with zero tests means story discovery
// is broken and must not go green.
import { execFileSync, spawnSync } from "node:child_process";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { selectStories } from "./changed-stories.mjs";

const uiDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

const defaultGit = (cwd, ...a) =>
  execFileSync("git", a, { cwd, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });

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
  const passthrough = args.filter((a) => a !== "--changed");
  const baseRef = env.VISUAL_BASE_REF || "origin/develop";
  const childEnv = { ...env };
  delete childEnv.SS_STORY_FILES;
  const full = (message) => ({
    run: true,
    message,
    env: childEnv,
    args: ["test", ...passthrough],
  });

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
    message: `visual: ${pick.files.join(", ")} (${pick.reason})`,
    env: { ...childEnv, SS_STORY_FILES: pick.files.join(",") },
    args: ["test", "--pass-with-no-tests", ...passthrough],
  };
}

function main() {
  const plan = planRun({ args: process.argv.slice(2), env: process.env });
  if (plan.message) console.log(plan.message);
  if (!plan.run) process.exit(plan.code);
  const cli = createRequire(import.meta.url).resolve("@playwright/test/cli");
  const run = spawnSync(process.execPath, [cli, ...plan.args], { cwd: uiDir, env: plan.env, stdio: "inherit" });
  process.exit(run.status ?? 1);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main();
