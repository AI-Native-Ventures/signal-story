// Tests for the shared schema checker. Plain node:test, no dependencies.
import { test } from "node:test";
import assert from "node:assert/strict";

import { MAX_REF_DEPTH, MAX_VALIDATE_STEPS, assertSupported, validate } from "../schema-lite.mjs";

const ok = (schema, value) => assert.ok(validate(schema, value).valid, JSON.stringify(validate(schema, value).errors));
const bad = (schema, value) => assert.equal(validate(schema, value).valid, false, JSON.stringify(value));

test("maximum and minimum are enforced", () => {
  const s = { type: "integer", minimum: 1, maximum: 100 };
  ok(s, 1);
  ok(s, 100);
  bad(s, 0);
  bad(s, 101);
  bad(s, 1.5);
  const n = { type: "number", maximum: 0.5 };
  ok(n, 0.5);
  bad(n, 0.51);
});

test("string, array and object limits", () => {
  bad({ type: "string", minLength: 2 }, "a");
  bad({ type: "string", maxLength: 2 }, "abc");
  ok({ type: "string", maxLength: 1 }, "\u{1F600}");
  bad({ type: "array", minItems: 1 }, []);
  bad({ type: "array", maxItems: 1 }, [1, 2]);
  bad({ type: "array", uniqueItems: true }, [1, 1]);
  const o = { type: "object", required: ["a"], additionalProperties: false, properties: { a: { type: "string" } } };
  ok(o, { a: "x" });
  bad(o, {});
  bad(o, { a: "x", b: 1 });
  bad(o, { a: 1 });
  bad({ type: "object", additionalProperties: { type: "integer" } }, { a: "x" });
});

test("enum, const, pattern, not, oneOf, anyOf, allOf", () => {
  ok({ enum: ["a", 1] }, 1);
  bad({ enum: ["a", 1] }, "b");
  ok({ const: { a: 1 } }, { a: 1 });
  bad({ const: { a: 1 } }, { a: 2 });
  ok({ type: "string", pattern: "^[a-z]+$" }, "abc");
  bad({ type: "string", pattern: "^[a-z]+$" }, "abc\n");
  bad({ not: { type: "string" } }, "x");
  ok({ not: { type: "string" } }, 1);
  ok({ oneOf: [{ type: "string" }, { type: "integer" }] }, 1);
  bad({ oneOf: [{ type: "number" }, { type: "integer" }] }, 1);
  ok({ anyOf: [{ type: "number" }, { type: "integer" }] }, 1);
  bad({ allOf: [{ type: "number" }, { maximum: 0 }] }, 1);
  ok({ type: ["string", "null"] }, null);
  bad({ type: ["string", "null"] }, 1);
});

test("dates must be real calendar dates", () => {
  const s = { type: "string", format: "date" };
  ok(s, "2026-12-08");
  ok(s, "2028-02-29");
  bad(s, "2026-02-31");
  bad(s, "2027-02-29");
  bad(s, "2026-13-01");
  bad(s, "8 December 2026");
  const t = { type: "string", format: "date-time" };
  ok(t, "2026-12-08T10:00:00Z");
  bad(t, "2026-12-08 10:00");
});

test("an unsupported keyword anywhere in the schema throws at load, visited or not", () => {
  const cases = [
    { type: "string", dependentSchemas: {} },
    { type: "object", properties: { never: { $ref: "#/x" } } },
    { type: "array", items: { if: {} } },
    { type: "object", additionalProperties: { exclusiveMinimum: 1 } },
    { oneOf: [{ type: "string" }, { contains: {} }] },
    { not: { propertyNames: {} } },
    { allOf: [{ patternProperties: {} }] },
    { type: "string", format: "uuid" },
    { type: "string", pattern: "(" },
    { oneOf: { type: "string" } },
  ];
  for (const schema of cases) {
    assert.throws(() => assertSupported(schema), /schema-lite/ , JSON.stringify(schema));
    // Even a value that never reaches the bad part is refused.
    assert.throws(() => validate(schema, schema.type === "object" ? {} : schema.type === "array" ? [] : "x"));
  }
  assert.throws(() => validate({ type: "object", properties: { absent: { enum: [1], $ref: "x" } } }, {}));
});

test("annotations are allowed and a supported schema passes the walk", () => {
  assertSupported({
    $schema: "https://json-schema.org/draft/2020-12/schema",
    title: "t",
    description: "d",
    type: "object",
    properties: { a: { type: "array", items: { type: "string", format: "date" } } },
  });
});

test("an unsupported format throws, on a value and on a path no value reaches", () => {
  assert.throws(() => validate({ type: "string", format: "uuid" }, "x"), /unsupported format "uuid"/);
  assert.throws(
    () => validate({ type: "object", properties: { absent: { type: "string", format: "email" } } }, {}),
    /unsupported format "email"/,
  );
  assert.throws(() => assertSupported({ type: "array", items: { type: "string", format: "uri" } }), /unsupported format "uri"/);
  ok({ type: "string", format: "date" }, "2026-12-08");
});

test("D5: local $ref to #/$defs/<name> works, others are refused", () => {
  const schema = {
    type: "object",
    additionalProperties: false,
    required: ["a", "list"],
    properties: { a: { $ref: "#/$defs/name" }, list: { type: "array", items: { $ref: "#/$defs/name" } } },
    $defs: { name: { type: "string", minLength: 1, maxLength: 3 } },
  };
  assert.ok(validate(schema, { a: "ab", list: ["x", "yz"] }).valid);
  assert.ok(!validate(schema, { a: "", list: [] }).valid);
  assert.ok(!validate(schema, { a: "ab", list: ["abcd"] }).valid);
  // A ref to a def that holds another ref.
  const chain = { $ref: "#/$defs/one", $defs: { one: { $ref: "#/$defs/two" }, two: { type: "integer", minimum: 1 } } };
  assert.ok(validate(chain, 2).valid);
  assert.ok(!validate(chain, 0).valid);
  for (const ref of ["https://example.test/s.json#/$defs/a", "other.json", "#", "#/properties/a", "#/$defs/a/b", "#/$defs/missing", "#/definitions/a", 5]) {
    const bad = { properties: { x: { $ref: ref } }, $defs: { a: { type: "string" } } };
    assert.throws(() => assertSupported(bad), /schema-lite/, String(ref));
  }
  // $defs only at the root, and a bad $defs name or body is refused.
  assert.throws(() => assertSupported({ properties: { x: { $defs: {} } } }), /root/);
  assert.throws(() => assertSupported({ $defs: { "a/b": {} } }), /not supported/);
  assert.throws(() => assertSupported({ $defs: { a: { oneOf: { x: 1 } } } }), /schema-lite/);
});

test("D5: a $ref cycle that never reads data is refused at load; a recursive shape stops at the depth limit", () => {
  assert.throws(() => assertSupported({ $ref: "#/$defs/a", $defs: { a: { $ref: "#/$defs/b" }, b: { $ref: "#/$defs/a" } } }), /cycle/);
  assert.throws(() => assertSupported({ $ref: "#/$defs/a", $defs: { a: { $ref: "#/$defs/a" } } }), /cycle/);
  // A tree that refers to itself through data is fine, to a depth.
  const tree = {
    $ref: "#/$defs/node",
    $defs: { node: { type: "object", additionalProperties: false, properties: { kids: { type: "array", items: { $ref: "#/$defs/node" } } } } },
  };
  assert.ok(validate(tree, { kids: [{ kids: [{}] }] }).valid);
  let deep = {};
  for (let i = 0; i < MAX_REF_DEPTH + 5; i++) deep = { kids: [deep] };
  const r = validate(tree, deep);
  assert.ok(!r.valid);
  assert.ok(r.errors.some((e) => /deeper than/.test(e)), r.errors.join("; "));
  let ok = {};
  for (let i = 0; i < 10; i++) ok = { kids: [ok] };
  assert.ok(validate(tree, ok).valid);
});

test("N5: a self-referencing anyOf or oneOf cannot go exponential, the step budget fails closed", () => {
  for (const keyword of ["anyOf", "oneOf", "allOf"]) {
    const schema = { $ref: "#/$defs/A", $defs: { A: { [keyword]: [{ $ref: "#/$defs/A" }, { $ref: "#/$defs/A" }] } } };
    // Best of five: the work is bounded by the budget every time, a busy machine is not.
    let ms = Infinity;
    let r;
    for (let i = 0; i < 5; i++) {
      const t0 = performance.now();
      r = validate(schema, "x");
      ms = Math.min(ms, performance.now() - t0);
    }
    assert.equal(r.valid, false, keyword);
    assert.ok(ms < 50, `${keyword}: ${ms.toFixed(1)} ms`);
    assert.ok(r.errors.some((e) => /stopped after/.test(e)) || r.errors.some((e) => /deeper than/.test(e)), r.errors.join("; "));
  }
  // Mutual recursion through two applicators.
  const mutual = {
    $ref: "#/$defs/A",
    $defs: { A: { anyOf: [{ $ref: "#/$defs/B" }, { $ref: "#/$defs/B" }] }, B: { oneOf: [{ $ref: "#/$defs/A" }, { $ref: "#/$defs/A" }] } },
  };
  let best = Infinity;
  for (let i = 0; i < 5; i++) {
    const t1 = performance.now();
    assert.equal(validate(mutual, 1).valid, false);
    best = Math.min(best, performance.now() - t1);
  }
  assert.ok(best < 50, `${best.toFixed(1)} ms`);
  // A budget error is a result, not a throw, and the next call starts from zero.
  const small = { type: "array", items: { type: "integer" } };
  assert.ok(validate(small, [1, 2, 3]).valid);
  assert.ok(!validate(small, new Array(MAX_VALIDATE_STEPS + 5).fill(1)).valid);
  assert.ok(validate(small, [1, 2, 3]).valid);
  // A big honest value under the budget still validates.
  assert.ok(validate(small, new Array(MAX_VALIDATE_STEPS - 5).fill(1)).valid);
  assert.equal(MAX_VALIDATE_STEPS, 10000);
});

test("a string over maxLength is refused before any pattern or not runs", () => {
  // The pattern is catastrophic on this text. Without the early refusal this never finishes.
  const slow = { type: "string", maxLength: 10, pattern: "^(a+)+$" };
  const text = `${"a".repeat(40)}b`;
  let best = Infinity;
  let r;
  for (let i = 0; i < 3; i++) {
    const t0 = performance.now();
    r = validate(slow, text);
    best = Math.min(best, performance.now() - t0);
  }
  assert.equal(r.valid, false);
  assert.deepEqual(r.errors, ["$: longer than 10"]);
  assert.ok(best < 50, `${best.toFixed(1)} ms`);
  // The same through a sibling `not`, which has no maxLength of its own.
  const sibling = { type: "string", maxLength: 10, not: { pattern: "^(a+)+$" } };
  const r2 = validate(sibling, text);
  assert.deepEqual(r2.errors, ["$: longer than 10"]);
  // A text over twice maxLength in UTF-16 units is refused without counting code points.
  const huge = "x".repeat(2_000_000);
  let fast = Infinity;
  for (let i = 0; i < 5; i++) {
    const t0 = performance.now();
    assert.equal(validate({ type: "string", maxLength: 5 }, huge).valid, false);
    fast = Math.min(fast, performance.now() - t0);
  }
  assert.ok(fast < 10, `${fast.toFixed(1)} ms for 2,000,000 characters`);
  // Astral characters count as one: 5 of them are inside maxLength 5, 11 UTF-16 units.
  assert.ok(validate({ type: "string", maxLength: 5 }, String.fromCodePoint(0x1f600).repeat(5)).valid);
  assert.ok(!validate({ type: "string", maxLength: 5 }, String.fromCodePoint(0x1f600).repeat(6)).valid);
});

