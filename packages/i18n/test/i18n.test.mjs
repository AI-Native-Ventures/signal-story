import assert from "node:assert/strict";
import { test } from "node:test";
import { t } from "../src/index.ts";

test("t returns the English text for a nested key", () => {
  assert.equal(t("signIn.title"), "Sign in");
});

test("t fills {name} placeholders", () => {
  assert.equal(t("test.hello", { name: "Ada" }), "Hello Ada");
  assert.equal(t("test.hello", { name: 7 }), "Hello 7");
});

test("t refuses unknown keys", () => {
  assert.throws(() => t("nope.missing"), /missing translation: nope.missing/);
  assert.throws(() => t("signIn.nope"), /missing translation: signIn.nope/);
});

test("t refuses a key that points at a group, not a string", () => {
  assert.throws(() => t("signIn"), /missing translation: signIn/);
});

test("t refuses inherited property names as keys", () => {
  assert.throws(() => t("constructor"), /missing translation: constructor/);
  assert.throws(
    () => t("signIn.__proto__"),
    /missing translation: signIn.__proto__/,
  );
});

test("t refuses a placeholder with no value", () => {
  assert.throws(() => t("test.hello"), /missing translation: test.hello/);
  assert.throws(
    () => t("test.hello", { other: "x" }),
    /missing translation: test.hello/,
  );
});
