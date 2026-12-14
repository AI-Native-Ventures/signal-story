import assert from "node:assert/strict";
import { test } from "node:test";
import { DEFAULT_MAX_RATIO, HARD_MAX_RATIO, limitFor } from "./ss-limits.mjs";

test("a screen gets 0.1% unless it is pinned, and the spec's 0.5% still holds as the ceiling", () => {
  assert.equal(DEFAULT_MAX_RATIO, 0.001);
  assert.equal(HARD_MAX_RATIO, 0.005);
  assert.equal(limitFor("admin/SignIn", {}, ["admin/SignIn"]), 0.001);
});

test("a pinned screen gets its own limit, with a reason", () => {
  const pinned = {
    "admin/Map": {
      maxRatio: 0.003,
      reason: "a map tile renders differently per GPU",
    },
  };
  assert.equal(limitFor("admin/Map", pinned, ["admin/Map"]), 0.003);
  assert.equal(
    limitFor("admin/Home", pinned, ["admin/Home", "admin/Map"]),
    0.001,
  );
});

test("a pinned limit above 0.5%, with no reason, or for an unknown screen is refused", () => {
  assert.throws(
    () =>
      limitFor("admin/A", { "admin/A": { maxRatio: 0.006, reason: "x" } }, [
        "admin/A",
      ]),
    /0\.5%/,
  );
  assert.throws(
    () =>
      limitFor("admin/A", { "admin/A": { maxRatio: 0.002, reason: "" } }, [
        "admin/A",
      ]),
    /reason/,
  );
  assert.throws(
    () =>
      limitFor("admin/A", { "admin/Z": { maxRatio: 0.002, reason: "x" } }, [
        "admin/A",
      ]),
    /admin\/Z/,
  );
});
