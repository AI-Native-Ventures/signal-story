// `pnpm -C desktop test:screens [--changed] [playwright args such as --grep SignIn]`
//
// Pixel-checks every screen in the registry (src/ss/harness/screens.ts) against its board, in Chromium, at 0.5%.
// With `--changed`, only the entries a change can affect run: those whose screen file, fixture or board differs from
// the base ref (VISUAL_BASE_REF, default origin/develop). A change to the library (packages/ui, packages/i18n), the
// harness, the checker or the pixel tools runs every entry. With no base ref, every entry runs.
// SS_SCREENS=admin/SignIn,admin/Home narrows a run by hand.
import { execFileSync, spawnSync } from "node:child_process";
import { realpathSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { boardOf } from "./ss-board.mjs";
import { parseRegistry, readRegistry } from "./ss-registry.mjs";

export { parseRegistry };

const desktopDir = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
);

const defaultGit = (cwd, ...a) =>
  execFileSync("git", a, {
    cwd,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
  });

/** A change under one of these runs every entry. */
const EVERYTHING = [
  "packages/ui/",
  "packages/i18n/",
  "tools/pixel/",
  "tools/refs/",
  "desktop/src/ss/harness/",
  "desktop/ss-harness.html",
  "desktop/vite.ss-harness.config.ts",
  "desktop/playwright.screens.config.ts",
  "desktop/tests/visual/ss-screens.browser.spec.ts",
  "desktop/scripts/ss-copy.mjs",
  "desktop/scripts/ss-limits.mjs",
  "desktop/scripts/ss-screen-rules.mjs",
  "desktop/scripts/ss-registry.mjs",
  "desktop/tests/visual/ss-harness.browser.spec.ts",
  "desktop/tests/visual/ss-screen-checks.ts",
  "desktop/tests/visual/fixtures/ss-harness/",
  "desktop/scripts/test-ss-screens.mjs",
  // The merge itself: a change here can affect every Phase 6 entry.
  "desktop/tests/visual/screens.p6.ts",
];
const SCREENS_DIR = "desktop/src/ss/screens/";
const SS_ROOT = "desktop/src/ss/";

/** The area folder of a Phase 6 screen: its first folder under desktop/src/ss ("agents" for agents/overview). */
function areaOf(dir) {
  const rest = dir.startsWith(SS_ROOT) ? dir.slice(SS_ROOT.length) : "";
  const first = rest.split("/")[0];
  return first ? `${SS_ROOT}${first}/` : `${dir}/`;
}

function changedFiles(git, root, baseRef) {
  // Two-dot tree compare against the base: no merge base needed, so a shallow clone is enough.
  const tracked = git(root, "diff", "--name-only", baseRef).split("\n");
  const untracked = git(
    root,
    "ls-files",
    "--others",
    "--exclude-standard",
  ).split("\n");
  return [...tracked, ...untracked]
    .filter(Boolean)
    .map((f) => f.replaceAll("\\", "/"));
}

/**
 * Decide what to run. Pure apart from the injected `git`, so the branches can be tested.
 * @returns {{ run: false, code: number, message: string } | { run: true, message?: string, env: object, args: string[] }}
 */
export function planRun({ args, env, registry, git = defaultGit }) {
  const changedMode = args.includes("--changed");
  const passthrough = args.filter((a) => a !== "--changed");
  const childEnv = { ...env };
  const playwrightArgs = [
    "test",
    "--config",
    "playwright.screens.config.ts",
    ...passthrough,
  ];
  const all = (message) => ({
    run: true,
    message,
    env: childEnv,
    args: playwrightArgs,
  });
  if (!changedMode) return all(undefined);

  const baseRef = env.VISUAL_BASE_REF || "origin/develop";
  let files;
  try {
    const root = git(desktopDir, "rev-parse", "--show-toplevel").trim();
    git(root, "rev-parse", "--verify", "--quiet", `${baseRef}^{commit}`);
    files = changedFiles(git, root, baseRef);
  } catch {
    return all(
      `screens: base ref ${baseRef} is not available, running every screen`,
    );
  }

  // Phase 1 to 5 screens share desktop/src/ss/screens/, so a file there is matched by its stem. A Phase 6 screen lives in a
  // folder of its own area (agents, browser, channels, needs, settings/rules, search): any change under that area, its
  // fixture, its board or the p6 file that registers it selects it. All derived from the registry, no folder list here.
  const inScreens = registry.filter((e) => `${e.dir}/` === SCREENS_DIR);
  const stems = new Set(inScreens.map((e) => e.file));
  const selected = new Set();
  for (const file of files) {
    if (EVERYTHING.some((prefix) => file.startsWith(prefix)))
      return all(`screens: every screen (${file} changed)`);
    if (file.startsWith(SCREENS_DIR)) {
      const stem = file
        .slice(SCREENS_DIR.length)
        .replace(/\.vm\.ts$|\.spec\.ts$|\.tsx$/, "");
      // A file in screens/ that no entry loads is a shared helper: it can affect any screen.
      if (!stems.has(stem))
        return all(`screens: every screen (${file} is shared)`);
      for (const e of inScreens) if (e.file === stem) selected.add(e.key);
      continue;
    }
    for (const e of registry) {
      if (
        file === `ui-refs/fixtures/${e.key}.json` ||
        file === `ui-refs/html/${e.board ?? e.key}.html` ||
        (e.from !== undefined && file === e.from) ||
        (`${e.dir}/` !== SCREENS_DIR && file.startsWith(areaOf(e.dir)))
      )
        selected.add(e.key);
    }
  }
  if (selected.size === 0) {
    return {
      run: false,
      code: 0,
      message: `screens: no screen affected by changes against ${baseRef}, nothing to run`,
    };
  }
  const keys = registry.filter((e) => selected.has(e.key)).map((e) => e.key);
  return {
    run: true,
    message: `screens: ${keys.join(", ")} (changed against ${baseRef})`,
    env: { ...childEnv, SS_SCREENS: keys.join(",") },
    args: playwrightArgs,
  };
}

/**
 * The registry entries (develop's readRegistry: screens.ts and every p6 file) with the board each one is checked against:
 * its own, or the one a crop key names in REF_SELECTORS (src/ss/harness/screens.ts).
 * @returns {Promise<(ReturnType<typeof readRegistry>[number] & { board: string })[]>}
 */
export async function loadRegistry() {
  const registryFile = path.join(
    desktopDir,
    "src",
    "ss",
    "harness",
    "screens.ts",
  );
  const { REF_SELECTORS } = await import(pathToFileURL(registryFile).href);
  return readRegistry(path.resolve(desktopDir, "..")).map((e) => ({
    ...e,
    board: boardOf(e.key, REF_SELECTORS).path,
  }));
}

async function main() {
  const registry = await loadRegistry();
  const plan = planRun({
    args: process.argv.slice(2),
    env: process.env,
    registry,
  });
  if (plan.message) console.log(plan.message);
  if (!plan.run) process.exit(plan.code);
  const cli = createRequire(import.meta.url).resolve("@playwright/test/cli");
  const run = spawnSync(process.execPath, [cli, ...plan.args], {
    cwd: desktopDir,
    env: plan.env,
    stdio: "inherit",
  });
  process.exit(run.status ?? 1);
}

// Compare real paths: a run through a symlinked directory must still run.
if (
  process.argv[1] &&
  realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))
)
  await main();
