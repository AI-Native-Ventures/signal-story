// Tests for the shared schema checker. Plain node:test, no dependencies.
import { test } from "node:test";
import assert from "node:assert/strict";

import { assertSupported, validate } from "../schema-lite.mjs";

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
