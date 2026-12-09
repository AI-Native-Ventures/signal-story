import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { byIdFrom, familySelected, narrowedFiles } from "./helpers.ts";

// A run narrowed with SS_STORY_FILES (every PR that touches one component) must not fail hand-written specs that look up a
// story by id. The specs themselves run in a browser (CI proves the narrowed run in the ui-visual job); these are the pieces
// that can be checked without one.

const testDir = path.dirname(fileURLToPath(import.meta.url));
const specs = readdirSync(testDir).filter((f) => f.endsWith(".spec.ts"));

async function withEnv(value, fn) {
  const before = process.env.SS_STORY_FILES;
  if (value === undefined) delete process.env.SS_STORY_FILES;
  else process.env.SS_STORY_FILES = value;
  try {
    return await fn();
  } finally {
    if (before === undefined) delete process.env.SS_STORY_FILES;
    else process.env.SS_STORY_FILES = before;
  }
}

test("a full run selects every family, a narrowed run only the named story files", async () => {
  await withEnv(undefined, async () => {
    assert.equal(narrowedFiles(), null);
    assert.equal(await familySelected("buttons.stories.tsx"), true);
  });
  await withEnv("icons.stories.tsx,status.stories.tsx", async () => {
    assert.deepEqual([...narrowedFiles()].sort(), ["icons.stories.tsx", "status.stories.tsx"]);
    assert.equal(await familySelected("buttons.stories.tsx"), false);
    assert.equal(await familySelected("buttons.stories.tsx", "status.stories.tsx"), true);
  });
  // An empty value is a full run, as in the planner.
  await withEnv("", async () => assert.equal(await familySelected("buttons.stories.tsx"), true));
});

test("byIdFrom resolves an id from the list it is given and names the missing one", () => {
  const find = byIdFrom([{ id: "a" }, { id: "b" }]);
  assert.equal(find("b").id, "b");
  assert.throws(() => find("c"), /no story c/);
});

test("every hand-written family spec skips itself when its story file is not selected", () => {
  // These run on the narrowed list and register no test for an unselected story, so they need no skip.
  const generic = new Set(["visual.spec.ts", "interaction.spec.ts", "loading.spec.ts"]);
  assert.ok(specs.length >= 15, specs.join(","));
  for (const file of specs.filter((f) => !generic.has(f))) {
    const text = readFileSync(path.join(testDir, file), "utf8");
    assert.match(text, /familySelected\(/, `${file} never calls familySelected, so a narrowed run would run it for any story file`);
    assert.match(text, /test\.skip\(/, `${file} never skips`);
  }
});

test("no spec looks a story up in the narrowed list and throws when it is missing", () => {
  for (const file of specs) {
    const text = readFileSync(path.join(testDir, file), "utf8");
    assert.doesNotMatch(text, /throw new Error\(`no story/, `${file} has its own "no story" lookup: use byIdFrom(await everyStory())`);
    // The narrowed list may drive a loop (it is empty or short on a narrowed run), but never an id lookup.
    assert.doesNotMatch(text, /await allStories\(\)\)\.find\(/, `${file} looks a story up by id in the narrowed list`);
  }
});
