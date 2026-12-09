import assert from "node:assert/strict";
import { test } from "node:test";
import { collapseText, copyDiff, describeCopyDiff } from "./ss-copy.mjs";

test("collapseText folds every run of whitespace (and nbsp) to one space and trims", () => {
  assert.equal(collapseText("  Sign \n in\t now  "), "Sign in now");
  assert.equal(collapseText(""), "");
});

test("equal copy has no difference", () => {
  assert.deepEqual(copyDiff("Sign in\nEmail", "Sign   in Email"), {
    missing: [],
    extra: [],
  });
  assert.equal(describeCopyDiff({ missing: [], extra: [] }), "");
});

test("a changed word is one missing and one extra", () => {
  assert.deepEqual(
    copyDiff("Email me a link to sign in", "Email me a link to sign on"),
    {
      missing: ["in"],
      extra: ["on"],
    },
  );
});

test("a dropped word is missing, an added word is extra", () => {
  assert.deepEqual(copyDiff("A b c", "A c"), { missing: ["b"], extra: [] });
  assert.deepEqual(copyDiff("A c", "A b c"), { missing: [], extra: ["b"] });
});

test("reordered words are reported (order is part of the copy)", () => {
  const diff = copyDiff("one two three", "one three two");
  assert.ok(diff.missing.length > 0 && diff.extra.length > 0);
});

test("the message names what is missing and what is extra, with a little context", () => {
  const message = describeCopyDiff(
    copyDiff("Check your email now", "Check your mail now"),
  );
  assert.match(message, /missing: "email"/);
  assert.match(message, /extra: "mail"/);
});
