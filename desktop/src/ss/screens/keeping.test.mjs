// The shared words and formats of the Keeping clients screens: money in whole cents, ages with plural keys, the payment words
// and the pager line.
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  addOnLabel,
  broughtInLabel,
  formatAge,
  formatRand,
  pagerRange,
  paymentLabel,
  paymentTone,
} from "./keeping.ts";

test("money: whole cents become rand with no float, and null stays empty", () => {
  assert.equal(formatRand(150000), "R1,500");
  assert.equal(formatRand(50000), "R500");
  assert.equal(formatRand(30000), "R300");
  assert.equal(formatRand(35000), "R350");
  assert.equal(formatRand(48333), "R483.33");
  assert.equal(formatRand(5), "R0.05");
  assert.equal(formatRand(0), "R0");
  assert.equal(formatRand(1234567800), "R12,345,678");
  assert.equal(formatRand(null), "");
});

test("age: minutes under an hour (never under 1), hours under a day, then days, with plural keys", () => {
  assert.equal(formatAge(0), "1 min");
  assert.equal(formatAge(59), "1 min");
  assert.equal(formatAge(1200), "20 min");
  assert.equal(formatAge(3599), "59 min");
  assert.equal(formatAge(3600), "1 hour");
  assert.equal(formatAge(10800), "3 hours");
  assert.equal(formatAge(86399), "23 hours");
  assert.equal(formatAge(86400), "1 day");
  assert.equal(formatAge(90000), "1 day");
  assert.equal(formatAge(172800), "2 days");
});

test("payment words come from the server enum", () => {
  assert.equal(paymentLabel({ state: "paid" }), "Paid");
  assert.equal(paymentLabel({ state: "failed", failures: 1 }), "Failed once");
  assert.equal(paymentLabel({ state: "failed", failures: 2 }), "Failed twice");
  assert.equal(
    paymentLabel({ state: "failed", failures: 4 }),
    "Failed 4 times",
  );
  assert.equal(paymentLabel({ state: "dueTomorrow" }), "Due tomorrow");
  assert.equal(paymentLabel({ state: "cancelling" }), "Cancelling");
  assert.equal(paymentLabel({ state: "paused" }), "Paused");
  assert.equal(paymentLabel({ state: "takenDown" }), "Taken down");
  assert.equal(paymentTone({ state: "paid" }), "success");
  assert.equal(paymentTone({ state: "failed", failures: 2 }), "danger");
  assert.equal(paymentTone({ state: "dueTomorrow" }), "neutral");
  assert.equal(paymentTone({ state: "cancelling" }), "attention");
});

test("add-on and source words, and the pager line", () => {
  assert.equal(addOnLabel("personSupport"), "A person for support");
  assert.equal(addOnLabel("menuOrders"), "Menu and WhatsApp orders");
  assert.equal(
    broughtInLabel({ kind: "person", name: "Lerato K." }),
    "Lerato K.",
  );
  assert.equal(
    broughtInLabel({ kind: "source", source: "friend" }),
    "Friend of a client",
  );
  assert.equal(
    pagerRange({
      from: 1,
      to: 8,
      total: 1120,
      hasPrevious: false,
      hasNext: true,
      previousCursor: null,
      nextCursor: "x",
    }),
    "1 to 8 of 1,120",
  );
});
