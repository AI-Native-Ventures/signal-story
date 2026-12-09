import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { RUN_ALL, runsEverything, selectStories } from "../scripts/changed-stories.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..", "..");

test("shared harness files run every story", () => {
  for (const file of [
    "packages/ui/src/tokens/tokens.json",
    "packages/ui/gallery/main.tsx",
    "packages/ui/gallery/types.ts",
    "packages/ui/test/visual.spec.ts",
    "packages/ui/playwright.config.ts",
    "tools/pixel/crop-ref.mjs",
    "ui-refs/html/admin/Main.html",
  ]) {
    assert.equal(runsEverything(file), true, file);
  }
  assert.equal(runsEverything("packages/ui/gallery/stories/icons.stories.tsx"), false);
  assert.equal(runsEverything("packages/ui/src/icons/Icon.tsx"), false);
  assert.equal(runsEverything("README.md"), false);
});

test("a component file selects only the stories that import it", () => {
  const pick = selectStories(["packages/ui/src/icons/paths.ts"], root);
  assert.equal(pick.all, false);
  // Every family story that draws an Icon imports paths.ts too, so more files may follow; unrelated ones may not.
  assert.ok(pick.files.includes("icons.stories.tsx"));
});

test("a story file selects itself", () => {
  const pick = selectStories(["packages/ui/gallery/stories/icons.stories.tsx"], root);
  assert.deepEqual(pick.files, ["icons.stories.tsx"]);
});

test("unrelated files select nothing", () => {
  const pick = selectStories(["README.md", "desktop/src/main.tsx"], root);
  assert.equal(pick.all, false);
  assert.deepEqual(pick.files, []);
});

test("a shared file selects every story", () => {
  const pick = selectStories(["packages/ui/gallery/main.tsx"], root);
  assert.equal(pick.all, true);
  assert.ok(pick.files.includes("icons.stories.tsx"));
});

function fixture(storySource) {
  const dir = mkdtempSync(path.join(tmpdir(), "ss-stories-"));
  mkdirSync(path.join(dir, "packages/ui/gallery/stories"), { recursive: true });
  writeFileSync(path.join(dir, "packages/ui/gallery/stories/a.stories.tsx"), storySource);
  return dir;
}

test("an import the scanner cannot follow runs every story", () => {
  const dir = fixture('import { x } from "./missing.js";\nexport const stories = [x];\n');
  try {
    const pick = selectStories(["packages/ui/src/anything.ts"], dir);
    assert.equal(pick.all, true);
    assert.match(pick.reason, /cannot follow import/);
    assert.deepEqual(pick.files, ["a.stories.tsx"]);
    // Nothing changed: still nothing to run.
    assert.deepEqual(selectStories([], dir).files, []);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("resolved imports are followed and unrelated changes select nothing", () => {
  const dir = fixture('import { x } from "../../src/x.ts";\nexport const stories = [x];\n');
  mkdirSync(path.join(dir, "packages/ui/src"), { recursive: true });
  writeFileSync(path.join(dir, "packages/ui/src/x.ts"), "export const x = 1;\n");
  try {
    assert.deepEqual(selectStories(["packages/ui/src/x.ts"], dir).files, ["a.stories.tsx"]);
    assert.deepEqual(selectStories(["packages/ui/src/y.ts"], dir).files, []);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("a changed component CSS file selects the stories that import its directory", () => {
  // No story imports Button.css (the gallery loads it with a glob), but buttons.stories.tsx imports Button.tsx.
  const pick = selectStories(["packages/ui/src/buttons/Button.css"], root);
  assert.equal(pick.all, false);
  assert.ok(pick.files.includes("buttons.stories.tsx"), pick.files.join(","));
  assert.ok(!pick.files.includes("icons.stories.tsx"));
});

test("component CSS in a directory no story imports runs every story, never none", () => {
  const dir = fixture('import { x } from "../../src/x/x.ts";\nexport const stories = [x];\n');
  mkdirSync(path.join(dir, "packages/ui/src/x"), { recursive: true });
  mkdirSync(path.join(dir, "packages/ui/src/orphan"), { recursive: true });
  writeFileSync(path.join(dir, "packages/ui/src/x/x.ts"), "export const x = 1;\n");
  try {
    assert.deepEqual(selectStories(["packages/ui/src/x/x.css"], dir).files, ["a.stories.tsx"]);
    const orphan = selectStories(["packages/ui/src/orphan/o.css"], dir);
    assert.equal(orphan.all, true);
    assert.match(orphan.reason, /no story imports its directory/);
    assert.deepEqual(orphan.files, ["a.stories.tsx"]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("a change that can alter a render without touching a story runs every story", () => {
  const stories = selectStories(["packages/ui/gallery/main.tsx"], root).files;
  assert.ok(stories.length >= 11, stories.join(","));
  for (const file of [
    // The i18n catalogue and code: a longer word wraps a button, a renamed key breaks t() at render time.
    "packages/i18n/locales/en.json",
    "packages/i18n/src/index.ts",
    "packages/i18n/package.json",
    // Dependencies and the workspace: a React or Playwright bump changes rendering.
    "pnpm-lock.yaml",
    "pnpm-workspace.yaml",
    "package.json",
    "tools/package.json",
    // The pipeline itself and the reference tools.
    ".github/workflows/ci.yml",
    "tools/refs/check-manifest.mjs",
  ]) {
    assert.equal(runsEverything(file), true, file);
    const pick = selectStories([file], root);
    assert.equal(pick.all, true, file);
    assert.deepEqual(pick.files, stories, file);
  }
});

/** The patterns of one paths-filter entry in ci.yml (`ui:` under the `changes` job): `a/b/**` or an exact file. */
export function filterPatterns(name, source = readFileSync(path.join(root, ".github/workflows/ci.yml"), "utf8")) {
  const lines = source.split("\n");
  const start = lines.findIndex((l, i) => l.trim() === `${name}:` && lines[i + 1]?.trim().startsWith("-"));
  assert.ok(start >= 0, `no ${name}: filter in ci.yml`);
  const indent = lines[start].search(/\S/);
  const patterns = [];
  for (const line of lines.slice(start + 1)) {
    if (line.trim() === "" || line.trim().startsWith("#")) continue;
    if (line.search(/\S/) <= indent) break;
    const m = line.match(/^\s*-\s*'([^']+)'\s*$/);
    assert.ok(m, `unexpected line in the ${name} filter: ${line}`);
    patterns.push(m[1]);
  }
  return patterns;
}

const matches = (pattern, file) => (pattern.endsWith("/**") ? file.startsWith(pattern.slice(0, -2)) : file === pattern);

test("the ui paths filter in ci.yml starts the plan for every file that runs every story", () => {
  const patterns = filterPatterns("ui");
  assert.ok(patterns.includes("packages/ui/**"), patterns.join(","));
  for (const entry of RUN_ALL) {
    // A directory entry stands for any file under it.
    const sample = entry.endsWith("/") ? `${entry}some-file.ext` : entry;
    assert.ok(
      patterns.some((p) => matches(p, sample)),
      `${entry} runs every story, but no pattern of the ui filter in ci.yml matches it, so a change to it never starts the plan`,
    );
  }
});

test("the filter check is not vacuous: it fails on a filter that lacks an entry, and unrelated paths do not match", () => {
  const without = `        filters: |
          ui:
            - 'packages/ui/**'
            - 'packages/i18n/**'
          tools:
            - 'tools/**'
`;
  const patterns = filterPatterns("ui", without);
  assert.deepEqual(patterns, ["packages/ui/**", "packages/i18n/**"]);
  const missing = RUN_ALL.filter((entry) => !patterns.some((p) => matches(p, entry.endsWith("/") ? `${entry}x` : entry)));
  assert.ok(missing.includes("pnpm-lock.yaml"), "a filter without the lockfile is caught");
  assert.ok(missing.includes(".github/workflows/ci.yml"));
  assert.equal(patterns.some((p) => matches(p, "README.md")), false);
});
