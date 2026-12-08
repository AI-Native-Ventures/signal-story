// `pnpm -C packages/ui test:visual [--changed] [playwright args]`
//
// Runs the visual and focus specs against the gallery. With `--changed`, only stories whose story file
// or imported component files differ from the base ref run (see changed-stories.mjs). If the base ref is
// not available, every story runs and one line says why.
import { execFileSync, spawnSync } from "node:child_process";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { selectStories } from "./changed-stories.mjs";

const uiDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);
const changedMode = args.includes("--changed");
const passthrough = args.filter((a) => a !== "--changed");
const baseRef = process.env.VISUAL_BASE_REF || "origin/develop";

const git = (cwd, ...a) => execFileSync("git", a, { cwd, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });

function changedFiles(root) {
  // Two-dot tree compare against the base: no merge base needed, so a shallow clone is enough.
  const tracked = git(root, "diff", "--name-only", baseRef).split("\n");
  const untracked = git(root, "ls-files", "--others", "--exclude-standard").split("\n");
  return [...tracked, ...untracked].filter(Boolean).map((f) => f.replaceAll("\\", "/"));
}

const env = { ...process.env };
delete env.SS_STORY_FILES;

if (changedMode) {
  let root;
  let files;
  let all = false;
  let why = "";
  try {
    root = git(uiDir, "rev-parse", "--show-toplevel").trim();
    git(root, "rev-parse", "--verify", "--quiet", `${baseRef}^{commit}`);
    if (process.env.GITHUB_EVENT_NAME === "push") {
      all = true;
      why = "push build, running every story";
    } else {
      files = changedFiles(root);
    }
  } catch {
    all = true;
    why = `base ref ${baseRef} is not available, running every story`;
  }
  if (all) {
    console.log(`visual: ${why}`);
  } else {
    const pick = selectStories(files, root);
    if (pick.files.length === 0) {
      console.log(`visual: no story affected by changes against ${baseRef}, nothing to run`);
      process.exit(0);
    }
    if (pick.all) {
      console.log(`visual: every story (${pick.reason})`);
    } else {
      console.log(`visual: ${pick.files.join(", ")} (${pick.reason})`);
      env.SS_STORY_FILES = pick.files.join(",");
    }
  }
}

const cli = createRequire(import.meta.url).resolve("@playwright/test/cli");
const run = spawnSync(process.execPath, [cli, "test", "--pass-with-no-tests", ...passthrough], { cwd: uiDir, env, stdio: "inherit" });
process.exit(run.status ?? 1);
