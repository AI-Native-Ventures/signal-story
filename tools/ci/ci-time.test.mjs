import { test } from "node:test";
import assert from "node:assert/strict";
import { BUDGET_MINUTES, overBudget, p90, report, toDurations } from "./ci-time.mjs";

test("p90 uses nearest rank", () => {
  assert.equal(p90([1,2,3,4,5,6,7,8,9,10]), 9);
  assert.equal(p90([12]), 12);
});
test("budget is 10 minutes at p90", () => {
  assert.equal(overBudget([5,6,7,8,9,9,9,9,9,10]), false);
  assert.equal(overBudget([5,6,7,8,9,9,9,9,11,12]), true);
});
test("empty list is not over budget", () => {
  assert.equal(overBudget([]), false);
});

const NOW = Date.parse("2026-12-09T12:00:00Z");
const at = (iso, minutes) => new Date(Date.parse(iso) + minutes * 60000).toISOString();
const run = (over) => ({
  attempt: 1,
  conclusion: "success",
  createdAt: "2026-12-08T10:00:00Z",
  startedAt: "2026-12-08T10:00:00Z",
  updatedAt: at("2026-12-08T10:00:00Z", 4),
  url: "https://example.invalid/run/1",
  ...over,
});

test("a run is measured from the start of the attempt to its last update", () => {
  const [d] = toDurations([run({})], NOW);
  assert.equal(d.minutes, 4);
});

test("a rerun does not count the wait before it: only the attempt's own duration", () => {
  // Created at 10:00, failed, and re-run 37 minutes later; the rerun itself took 1.42 minutes (PR 17, attempt 2).
  const rerun = run({
    attempt: 2,
    startedAt: "2026-12-08T10:36:00Z",
    updatedAt: at("2026-12-08T10:36:00Z", 1.42),
  });
  const [d] = toDurations([rerun], NOW);
  assert.ok(Math.abs(d.minutes - 1.42) < 1e-9, `${d.minutes}`);
  // The old measure, updatedAt - createdAt, would have said 37.42.
  assert.ok((Date.parse(rerun.updatedAt) - Date.parse(rerun.createdAt)) / 60000 > 37);
});

test("a record without startedAt falls back to createdAt", () => {
  const [d] = toDurations([run({ startedAt: undefined })], NOW);
  assert.equal(d.minutes, 4);
});

test("cancelled and unfinished attempts are skipped", () => {
  const runs = [run({ conclusion: "cancelled" }), run({ conclusion: "" }), run({ conclusion: null }), run({ conclusion: "failure" })];
  assert.equal(toDurations(runs, NOW).length, 1);
});

test("only the last 7 days count, by the attempt's own start", () => {
  const old = run({ startedAt: "2026-12-01T11:00:00Z", createdAt: "2026-12-01T11:00:00Z", updatedAt: "2026-12-01T11:05:00Z" });
  assert.equal(toDurations([old], NOW).length, 0);
  // Created long ago but re-run today: the rerun is from today.
  const rerunToday = run({ createdAt: "2026-11-20T10:00:00Z", startedAt: "2026-12-09T10:00:00Z", updatedAt: "2026-12-09T10:03:00Z" });
  assert.equal(toDurations([rerunToday], NOW).length, 1);
});

test("exactly 10.0 minutes at p90 is inside the budget; a little more is over", () => {
  const ten = Array.from({ length: 10 }, () =>
    run({ updatedAt: at("2026-12-08T10:00:00Z", BUDGET_MINUTES) }),
  );
  const exact = toDurations(ten, NOW).map((d) => d.minutes);
  assert.deepEqual(exact, Array(10).fill(10));
  assert.equal(overBudget(exact), false, "10.0 is not over a 10 minute budget");
  const over = toDurations(
    ten.map((r) => ({ ...r, updatedAt: at("2026-12-08T10:00:00Z", 10.01) })),
    NOW,
  ).map((d) => d.minutes);
  assert.equal(overBudget(over), true);
});

test("a rerun does not push a healthy week over budget (the 9 Dec case)", () => {
  // Nine 4 minute runs and one rerun that waited 37 minutes: by the old measure p90 was 37, by the attempt it is 4.
  const runs = [
    ...Array.from({ length: 9 }, () => run({})),
    run({ attempt: 2, startedAt: "2026-12-08T10:36:00Z", updatedAt: at("2026-12-08T10:36:00Z", 1.4) }),
  ];
  const minutes = toDurations(runs, NOW).map((d) => d.minutes);
  assert.equal(overBudget(minutes), false);
  assert.equal(p90(minutes), 4);
});

test("the report names the attempt of a rerun", () => {
  const { text, over } = report(toDurations([run({ attempt: 2 })], NOW));
  assert.match(text, /\(attempt 2\)/);
  assert.equal(over, false);
});
