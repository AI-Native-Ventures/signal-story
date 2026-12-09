// A small JSON Schema checker for the agent packs, so the pack tests need no dependency.
//
// It implements only the keywords the pack schemas use. A schema that uses any other
// keyword makes validate() throw, so a schema can never be silently under-checked.
// Shared by every agent pack (agents/ss/shared). The whole schema is checked once, up
// front, for unsupported keywords and formats, whether or not a value ever reaches them.

const ANNOTATIONS = new Set(["$schema", "$id", "title", "description", "$comment", "examples", "default"]);
const KEYWORDS = new Set([
  "type",
  "enum",
  "const",
  "properties",
  "required",
  "additionalProperties",
  "items",
  "minItems",
  "maxItems",
  "uniqueItems",
  "minLength",
  "maxLength",
  "pattern",
  "format",
  "minimum",
  "maximum",
  "oneOf",
  "anyOf",
  "allOf",
  "not",
]);
function isRealDate(text) {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(text);
  if (!m) return false;
  const [y, mo, d] = [Number(m[1]), Number(m[2]), Number(m[3])];
  const t = new Date(Date.UTC(y, mo - 1, d));
  return t.getUTCFullYear() === y && t.getUTCMonth() === mo - 1 && t.getUTCDate() === d;
}

const FORMATS = {
  date: { test: isRealDate },
  "date-time": /^\d{4}-(0[1-9]|1[0-2])-(0[1-9]|[12]\d|3[01])T([01]\d|2[0-3]):[0-5]\d:[0-5]\d(\.\d+)?(Z|[+-]([01]\d|2[0-3]):[0-5]\d)$/,
};

function typeOf(v) {
  if (v === null) return "null";
  if (Array.isArray(v)) return "array";
  if (Number.isInteger(v)) return "integer";
  return typeof v; // string, number, boolean, object
}

function typeMatches(want, v) {
  const t = typeOf(v);
  if (want === t) return true;
  return want === "number" && t === "integer";
}

function deepEqual(a, b) {
  return JSON.stringify(a) === JSON.stringify(b);
}

function check(schema, value, path, errors) {
  if (schema === true) return;
  if (schema === false) {
    errors.push(`${path}: not allowed`);
    return;
  }
  if (schema.type !== undefined) {
    const types = Array.isArray(schema.type) ? schema.type : [schema.type];
    if (!types.some((t) => typeMatches(t, value))) {
      errors.push(`${path}: expected ${types.join(" or ")}, got ${typeOf(value)}`);
      return;
    }
  }
  if (schema.enum !== undefined && !schema.enum.some((e) => deepEqual(e, value))) {
    errors.push(`${path}: not one of ${JSON.stringify(schema.enum)}`);
  }
  if (schema.const !== undefined && !deepEqual(schema.const, value)) {
    errors.push(`${path}: must equal ${JSON.stringify(schema.const)}`);
  }
  if (typeof value === "string") {
    const len = [...value].length;
    if (schema.minLength !== undefined && len < schema.minLength) errors.push(`${path}: shorter than ${schema.minLength}`);
    if (schema.maxLength !== undefined && len > schema.maxLength) errors.push(`${path}: longer than ${schema.maxLength}`);
    if (schema.pattern !== undefined && !new RegExp(schema.pattern, "u").test(value)) {
      errors.push(`${path}: does not match ${schema.pattern}`);
    }
    if (schema.format !== undefined) {
      const re = FORMATS[schema.format];
      if (!re) throw new Error(`schema-lite: unsupported format "${schema.format}" at ${path}`);
      if (!re.test(value)) errors.push(`${path}: not a ${schema.format}`);
    }
  }
  if (typeof value === "number") {
    if (schema.minimum !== undefined && value < schema.minimum) errors.push(`${path}: below ${schema.minimum}`);
    if (schema.maximum !== undefined && value > schema.maximum) errors.push(`${path}: above ${schema.maximum}`);
  }
  if (Array.isArray(value)) {
    if (schema.minItems !== undefined && value.length < schema.minItems) errors.push(`${path}: fewer than ${schema.minItems} items`);
    if (schema.maxItems !== undefined && value.length > schema.maxItems) errors.push(`${path}: more than ${schema.maxItems} items`);
    if (schema.uniqueItems && new Set(value.map((v) => JSON.stringify(v))).size !== value.length) {
      errors.push(`${path}: items are not unique`);
    }
    if (schema.items !== undefined) value.forEach((v, i) => check(schema.items, v, `${path}[${i}]`, errors));
  }
  if (typeOf(value) === "object") {
    const props = schema.properties ?? {};
    for (const key of schema.required ?? []) {
      if (!Object.hasOwn(value, key)) errors.push(`${path}: missing "${key}"`);
    }
    for (const [key, v] of Object.entries(value)) {
      if (Object.hasOwn(props, key)) {
        check(props[key], v, `${path}.${key}`, errors);
      } else if (schema.additionalProperties === false) {
        errors.push(`${path}: unexpected property "${key}"`);
      } else if (schema.additionalProperties && typeof schema.additionalProperties === "object") {
        check(schema.additionalProperties, v, `${path}.${key}`, errors);
      }
    }
  }
  if (schema.allOf) schema.allOf.forEach((s) => check(s, value, path, errors));
  if (schema.anyOf) {
    const passes = schema.anyOf.filter((s) => run(s, value, path).length === 0).length;
    if (passes < 1) errors.push(`${path}: matches none of anyOf`);
  }
  if (schema.oneOf) {
    const passes = schema.oneOf.filter((s) => run(s, value, path).length === 0).length;
    if (passes !== 1) errors.push(`${path}: matches ${passes} of oneOf, expected exactly 1`);
  }
  if (schema.not !== undefined && run(schema.not, value, path).length === 0) {
    errors.push(`${path}: matches a forbidden shape`);
  }
}

function run(schema, value, path) {
  const errors = [];
  check(schema, value, path, errors);
  return errors;
}

const SUBSCHEMA_LISTS = ["allOf", "anyOf", "oneOf"];

/**
 * Walk the whole schema once. Throws on a keyword or format this checker does not
 * implement, a pattern that does not compile, or a malformed list of subschemas.
 */
export function assertSupported(schema, path = "$") {
  if (schema === true || schema === false) return;
  if (!schema || typeof schema !== "object" || Array.isArray(schema)) {
    throw new Error(`schema-lite: ${path} is not a schema`);
  }
  for (const key of Object.keys(schema)) {
    if (!KEYWORDS.has(key) && !ANNOTATIONS.has(key)) {
      throw new Error(`schema-lite: unsupported keyword "${key}" at ${path}`);
    }
  }
  if (schema.format !== undefined && !FORMATS[schema.format]) {
    throw new Error(`schema-lite: unsupported format "${schema.format}" at ${path}`);
  }
  if (schema.pattern !== undefined) {
    try {
      new RegExp(schema.pattern, "u");
    } catch (e) {
      throw new Error(`schema-lite: pattern at ${path} does not compile: ${e.message}`);
    }
  }
  for (const [name, sub] of Object.entries(schema.properties ?? {})) {
    assertSupported(sub, `${path}.${name}`);
  }
  if (schema.items !== undefined) assertSupported(schema.items, `${path}[]`);
  if (schema.additionalProperties !== undefined && typeof schema.additionalProperties === "object") {
    assertSupported(schema.additionalProperties, `${path}.*`);
  }
  if (schema.not !== undefined) assertSupported(schema.not, `${path}.not`);
  for (const list of SUBSCHEMA_LISTS) {
    if (schema[list] === undefined) continue;
    if (!Array.isArray(schema[list])) throw new Error(`schema-lite: ${path}.${list} must be a list`);
    schema[list].forEach((sub, i) => assertSupported(sub, `${path}.${list}[${i}]`));
  }
}

const checked = new WeakSet();

/** Check a value against a schema. Returns { valid, errors }. */
export function validate(schema, value) {
  if (typeof schema === "object" && schema !== null && !checked.has(schema)) {
    assertSupported(schema);
    checked.add(schema);
  }
  const errors = run(schema, value, "$");
  return { valid: errors.length === 0, errors };
}
