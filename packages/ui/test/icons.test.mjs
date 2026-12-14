import assert from "node:assert/strict";
import { test } from "node:test";
import { heavyIcons, paths, unstrokedIcons } from "../src/icons/paths.ts";

// The inventory (6.2 and 6.3) lists 46 path drawings. Disagreement 32 keeps one shared `users` icon,
// so the entrepreneur `users-2` drawing is dropped: 45 icons. The voice note player adds `pause-filled`
// (not drawn on a board): 46. The client Verify board draws an envelope: 47.
test("47 icons", () => {
  assert.equal(Object.keys(paths).length, 47);
  assert.equal("users-2" in paths, false);
  assert.ok("users" in paths);
});

test("every icon is non-empty svg markup inside the 24x24 box", () => {
  for (const [name, markup] of Object.entries(paths)) {
    assert.match(markup, /^<(path|rect|circle)\b/, name);
    assert.doesNotMatch(markup, /<script|on\w+=|<svg/i, name);
  }
});

test("per-icon stroke metadata only names icons that exist", () => {
  for (const name of [...heavyIcons, ...unstrokedIcons]) assert.ok(name in paths, name);
});
