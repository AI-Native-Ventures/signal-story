import assert from "node:assert/strict";
import { test } from "node:test";
import { formatRand, parseRand } from "./money.ts";

test("formatRand writes whole cents as the boards do", () => {
  assert.equal(formatRand(0), "R0");
  assert.equal(formatRand(30000), "R300");
  assert.equal(formatRand(150000), "R1,500");
  assert.equal(formatRand(500000), "R5,000");
  assert.equal(formatRand(123456789), "R1,234,567.89");
  assert.equal(formatRand(36667), "R366.67");
  assert.equal(formatRand(5), "R0.05");
  assert.equal(formatRand(-10000), "-R100");
});

test("parseRand reads what a person types, and refuses what is not an amount", () => {
  assert.equal(parseRand("R300"), 30000);
  assert.equal(parseRand("300"), 30000);
  assert.equal(parseRand(" R 1,500 "), 150000);
  assert.equal(parseRand("R1 500"), 150000);
  assert.equal(parseRand("300.5"), 30050);
  assert.equal(parseRand("R366.67"), 36667);
  assert.equal(parseRand("R0"), 0);
  for (const bad of ["", "R", "abc", "-5", "R300.123", "1.5e3", "R300x"]) {
    assert.equal(parseRand(bad), undefined, bad);
  }
  assert.equal(parseRand("99999999999999999999"), undefined, "never rounded");
});

test("what formatRand writes parseRand reads back", () => {
  for (const cents of [0, 5, 100, 36667, 150000, 123456789]) {
    assert.equal(parseRand(formatRand(cents)), cents);
  }
});
