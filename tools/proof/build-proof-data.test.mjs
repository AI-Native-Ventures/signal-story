import assert from "node:assert/strict";
import { test } from "node:test";
import { planSlices, splitBySize, summarize, testGroup } from "./build-proof-data.mjs";

const res = (id, ratio, pass = true, extra = {}) => ({ id, family: id.split("-")[0], board: "B", nth: 0, ratio, diffPixels: 0, ink: 1, width: 10, height: 10, pass, ...extra });
const story = (id, hasRef = true) => ({ id, family: id.split("-")[0], hasRef });

test("testGroup maps spec files to a group", () => {
  assert.equal(testGroup("lists-content.spec.ts"), "lists");
  assert.equal(testGroup("surfaces-content.spec.ts"), "surfaces");
  assert.equal(testGroup("controls.spec.ts"), "controls");
  assert.equal(testGroup("visual.spec.ts"), "visual");
});

test("summarize counts stories, passes, the worst ratios and interactive tests per family", () => {
  const stories = [story("buttons-a"), story("buttons-b"), story("buttons-c", false), story("fields-a")];
  const results = [
    res("buttons-a", 0.001),
    res("buttons-b", 0.004, false, { reason: "pixels" }),
    res("buttons-a", 0.002), // a rerun: the last line wins
    res("fields-a", 0),
  ];
  const tests = [
    { title: "matches board: buttons-a", file: "visual.spec.ts", status: "passed" },
    { title: "matches board: buttons-b", file: "visual.spec.ts", status: "failed" },
    { title: "matches board: fields-a", file: "visual.spec.ts", status: "failed" }, // failed for a non-pixel reason
    { title: "Enter activates: buttons-a", file: "buttons.spec.ts", status: "passed" },
    { title: "x", file: "buttons.spec.ts", status: "failed" },
    { title: "y", file: "lists-content.spec.ts", status: "skipped" },
  ];
  const s = summarize({ results, tests, stories });
  assert.deepEqual(s.families.buttons, {
    stories: 3,
    withRef: 2,
    captured: 2,
    passing: 1,
    failing: 1,
    maxRatio: 0.004,
    interactive: { passed: 1, failed: 1, skipped: 0, total: 2 },
  });
  assert.equal(s.families.fields.passing, 0, "a pixel pass whose visual test failed is not a pass");
  assert.equal(s.families.lists.interactive.skipped, 1);
  assert.equal(s.totals.stories, 4);
  assert.equal(s.totals.captured, 3);
  assert.deepEqual(s.totals.visualTests, { passed: 1, failed: 2, skipped: 0, total: 3 });
  assert.deepEqual(s.totals.interactiveTests, { passed: 1, failed: 1, skipped: 1, total: 3 });
  assert.deepEqual(s.worst10.map((w) => w.id), ["buttons-b", "buttons-a", "fields-a"]);
  assert.equal(s.worst10[0].reason, "pixels");
});

test("worst10 holds at most ten", () => {
  const results = Array.from({ length: 15 }, (_, i) => res(`icon-${i}`, i / 1000));
  const s = summarize({ results, tests: [], stories: [] });
  assert.equal(s.worst10.length, 10);
  assert.equal(s.worst10[0].id, "icon-14");
});

test("splitBySize keeps every chunk under the limit and loses nothing", () => {
  const items = Array.from({ length: 10 }, (_, i) => ({ i, n: 100 }));
  const chunks = splitBySize(items, 350, (it) => it.n);
  assert.deepEqual(chunks.map((c) => c.length), [3, 3, 3, 1]);
  assert.deepEqual(chunks.flat(), items);
  assert.deepEqual(splitBySize([{ n: 999 }], 100, (it) => it.n), [[{ n: 999 }]]);
  assert.deepEqual(splitBySize([], 100, () => 0), []);
});

test("planSlices cuts a tall page at a row and covers it without gaps", () => {
  assert.deepEqual(planSlices(900, [0, 100], 1000), [[0, 900]]);
  const slices = planSlices(2500, [0, 400, 900, 1400, 1900, 2200], 1000);
  assert.equal(slices[0][0], 0);
  assert.equal(slices.at(-1)[1], 2500);
  for (let i = 1; i < slices.length; i++) assert.equal(slices[i][0], slices[i - 1][1]);
  for (const [a, b] of slices) assert.ok(b - a <= 1000);
  assert.deepEqual(slices, [[0, 900], [900, 1900], [1900, 2500]]);
  // A row taller than the limit is cut where it must be.
  assert.deepEqual(planSlices(2500, [0], 1000), [[0, 1000], [1000, 2000], [2000, 2500]]);
});
