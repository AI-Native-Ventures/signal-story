// Which story files does a change affect? Used by `test:visual --changed`.
//
// A story file is affected when it, or any file it imports (followed through relative imports inside
// packages/ui), is in the changed list. A change to shared harness files affects every story.
//
// Component CSS is not imported by any story (the gallery loads src/**/*.css with a glob, because Node cannot
// import .css from the story files). So a changed src/<dir>/*.css selects the stories that import any file in
// that same directory; a changed CSS file that no story shares a directory with runs every story, never none.
import { readFileSync, readdirSync, statSync } from "node:fs";
import path from "node:path";

// Repo-relative prefixes and files that run every story when they change: anything whose change can alter a render without
// touching a story or a component file. The i18n catalogue is one (a longer word wraps a button, a renamed key breaks `t()`),
// the lockfile is another (a React or Playwright bump), and so are the workspace and root manifests and the CI file itself.
// test/changed-stories.test.mjs checks that the `ui` paths filter in .github/workflows/ci.yml matches every entry, so a change
// to one of these files always starts the plan.
export const RUN_ALL = [
  "packages/ui/src/tokens/",
  "packages/ui/src/fonts.css",
  "packages/ui/assets/",
  "packages/ui/test/",
  "packages/ui/playwright.config.ts",
  "packages/ui/vite.config.ts",
  "packages/ui/tsconfig.json",
  "packages/ui/package.json",
  "packages/ui/scripts/test-visual.mjs",
  "packages/ui/scripts/changed-stories.mjs",
  "packages/i18n/",
  "tools/pixel/",
  "tools/refs/",
  "tools/package.json",
  "ui-refs/",
  "pnpm-lock.yaml",
  "pnpm-workspace.yaml",
  "package.json",
  ".github/workflows/ci.yml",
];

const GALLERY = "packages/ui/gallery/";
const STORIES = "packages/ui/gallery/stories/";

/** The gallery shell (not the stories) is shared by every story. */
export function runsEverything(file) {
  if (file.startsWith(GALLERY) && !file.startsWith(STORIES)) return true;
  return RUN_ALL.some((p) => (p.endsWith("/") ? file.startsWith(p) : file === p));
}

const IMPORT_RE = /(?:\bfrom\s*|\bimport\s*\(?\s*)["'](\.{1,2}\/[^"']+)["']/g;
const EXTENSIONS = ["", ".ts", ".tsx", ".css", ".mjs"];

function isFile(f) {
  try {
    return statSync(f).isFile();
  } catch {
    return false;
  }
}

function resolveImport(fromFile, spec, root) {
  const base = path.posix.normalize(path.posix.join(path.posix.dirname(fromFile), spec));
  return EXTENSIONS.map((e) => base + e).find((f) => isFile(path.join(root, f)));
}

/**
 * Repo-relative files a story file depends on (itself included), limited to packages/ui, and the relative
 * imports that did not resolve to a file (a directory index, a .js specifier for a .ts file, an alias).
 */
export function storyDependencies(storyFile, root) {
  const seen = new Set();
  const unresolved = [];
  const visit = (file) => {
    if (seen.has(file)) return;
    seen.add(file);
    if (!/\.(tsx?|mjs)$/.test(file)) return;
    const source = readFileSync(path.join(root, file), "utf8");
    for (const match of source.matchAll(IMPORT_RE)) {
      const resolved = resolveImport(file, match[1], root);
      if (!resolved) unresolved.push(`${file} imports ${match[1]}`);
      else if (resolved.startsWith("packages/ui/")) visit(resolved);
    }
  };
  visit(storyFile);
  return { seen, unresolved };
}

/**
 * @param {string[]} changed repo-relative changed files
 * @param {string} root repo root
 * @returns {{ all: boolean, reason: string, files: string[] }} story file names (not paths) to run
 */
export function selectStories(changed, root) {
  const storiesDir = path.join(root, STORIES);
  const storyFiles = readdirSync(storiesDir).filter((f) => f.endsWith(".stories.tsx")).sort();
  const shared = changed.find(runsEverything);
  if (shared) return { all: true, reason: `${shared} changed`, files: storyFiles };
  const files = [];
  const cssChanged = changed.filter((f) => f.startsWith("packages/ui/src/") && f.endsWith(".css"));
  const cssDirs = new Set(cssChanged.map((f) => path.posix.dirname(f)));
  const cssDirsUsed = new Set();
  for (const name of storyFiles) {
    const { seen, unresolved } = storyDependencies(STORIES + name, root);
    // An import the scanner cannot follow could hide a dependency: do not guess, run everything.
    if (unresolved.length > 0 && changed.length > 0) {
      return { all: true, reason: `cannot follow import: ${unresolved[0]}`, files: storyFiles };
    }
    let affected = changed.some((f) => seen.has(f));
    for (const dep of seen) {
      const dir = path.posix.dirname(dep);
      if (cssDirs.has(dir)) {
        affected = true;
        cssDirsUsed.add(dir);
      }
    }
    if (affected) files.push(name);
  }
  const orphan = cssChanged.find((f) => !cssDirsUsed.has(path.posix.dirname(f)));
  if (orphan) return { all: true, reason: `${orphan} changed and no story imports its directory`, files: storyFiles };
  return { all: false, reason: "story or component files changed", files };
}
