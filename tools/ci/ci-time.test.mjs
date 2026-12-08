import { test } from "node:test";
import assert from "node:assert/strict";
import { p90, overBudget } from "./ci-time.mjs";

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
