import assert from "node:assert/strict";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { runsEverything, selectStories } from "../scripts/changed-stories.mjs";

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
  assert.deepEqual(pick.files, ["icons.stories.tsx"]);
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
