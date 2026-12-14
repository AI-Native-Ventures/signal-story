// The client copy of formatRand: edge values beside the client screens, pinning the same cases the desktop copy
// pins (desktop/src/ss/shared/money.test.mjs), so the two copies cannot drift apart unnoticed.
import assert from "node:assert/strict";
import { test } from "node:test";
import { formatRand } from "./money.ts";

test("formatRand writes whole cents as the boards do", () => {
  assert.equal(formatRand(0), "R0");
  assert.equal(formatRand(5), "R0.05");
  assert.equal(formatRand(30000), "R300");
  assert.equal(formatRand(150000), "R1,500");
  assert.equal(formatRand(500000), "R5,000");
  assert.equal(formatRand(123456789), "R1,234,567.89");
  assert.equal(formatRand(36667), "R366.67");
  assert.equal(formatRand(-10000), "-R100");
});
