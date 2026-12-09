import assert from "node:assert/strict";
import { readFileSync, readdirSync, statSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { feedbackWithout, hoverOutsideMedia, rules, stripComments } from "./css-rules.mjs";

// The rules every component follows, checked over ALL of packages/ui/src (not one family at a time), so a new file in any
// family is held to them from its first commit: values only from tokens, light only, no hover that sticks on a touch screen,
// busy controls without hover or press, and every string through t().

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const src = path.join(root, "src");

function* walk(dir) {
  for (const name of readdirSync(dir)) {
    const full = path.join(dir, name);
    if (statSync(full).isDirectory()) yield* walk(full);
    else yield full;
  }
}
const all = [...walk(src)];
const rel = (f) => path.relative(root, f);
const read = (f) => readFileSync(f, "utf8");

// tokens/ holds the generated values themselves (the one place a hex colour or a translate literal belongs).
const componentCss = all.filter((f) => f.endsWith(".css") && !f.includes(`${path.sep}tokens${path.sep}`));
const componentCode = all.filter((f) => /\.tsx?$/.test(f) && !f.includes(`${path.sep}tokens${path.sep}`));
const tokensCss = read(path.join(src, "tokens", "tokens.css"));
const en = JSON.parse(read(path.join(root, "..", "i18n", "locales", "en.json")));

test("the checks reach every component CSS file", () => {
  assert.ok(componentCss.length >= 80, `only ${componentCss.length} CSS files found`);
  for (const dir of ["buttons", "choices", "fields", "frames", "lists", "shells", "status", "surfaces"]) {
    assert.ok(
      componentCss.some((f) => f.includes(`${path.sep}${dir}${path.sep}`)),
      `no CSS found in src/${dir}`,
    );
  }
});

test("no raw hex colour, colour function or px font size in component CSS", () => {
  for (const file of componentCss) {
    const text = stripComments(read(file));
    assert.doesNotMatch(text, /#[0-9a-fA-F]{3,8}\b/, `${rel(file)} has a raw hex colour`);
    assert.doesNotMatch(text, /\b(?:rgba?|hsla?)\(/, `${rel(file)} has a raw colour function`);
    assert.doesNotMatch(text, /font(-size)?\s*:[^;]*\d+(\.\d+)?px/, `${rel(file)} has a px font size`);
  }
});

test("no raw hex colour or colour function in component code (icons draw in currentColor)", () => {
  for (const file of componentCode) {
    const text = read(file).replace(/\/\*[\s\S]*?\*\//g, "").replace(/(^|[^:])\/\/.*$/gm, "$1");
    assert.doesNotMatch(text, /#[0-9a-fA-F]{6}\b|#[0-9a-fA-F]{3}\b(?![0-9a-zA-Z])/, `${rel(file)} has a raw hex colour`);
    assert.doesNotMatch(text, /\b(?:rgba?|hsla?)\(/, `${rel(file)} has a raw colour function`);
  }
});

test("no component CSS moves a control by a literal: the press nudge comes from a token", () => {
  for (const file of componentCss) {
    assert.doesNotMatch(stripComments(read(file)), /transform\s*:\s*[^;]*translate\w*\(/, `${rel(file)} has a literal translate`);
  }
});

test("component CSS is light only", () => {
  for (const file of componentCss) {
    assert.doesNotMatch(read(file), /prefers-color-scheme/, rel(file));
  }
});

test("every --ss- variable the CSS reads exists, in tokens.css or as a hook the component sets itself", () => {
  const local = new Set();
  for (const file of componentCss) for (const m of stripComments(read(file)).matchAll(/(--ss-[a-z0-9-]+)\s*:/g)) local.add(m[1]);
  for (const file of componentCss) {
    for (const m of stripComments(read(file)).matchAll(/var\(\s*(--ss-[a-z0-9-]+)/g)) {
      assert.ok(tokensCss.includes(`  ${m[1]}:`) || local.has(m[1]), `${rel(file)} reads ${m[1]}, which is not defined anywhere`);
    }
  }
});

test("every real :hover rule sits inside @media (hover: hover), at any nesting depth", () => {
  for (const file of componentCss) {
    const outside = hoverOutsideMedia(read(file)).map((r) => r.selector);
    assert.deepEqual(outside, [], `${rel(file)}: a tap on a phone would leave these in their hover look`);
  }
});

test("the hover check is not vacuous", () => {
  const sticky = ".a:hover { color: red; }";
  assert.equal(hoverOutsideMedia(sticky).length, 1, "a bare :hover rule is caught");
  assert.equal(hoverOutsideMedia("@media (hover: hover) { .a:hover { color: red; } }").length, 0);
  assert.equal(hoverOutsideMedia("@media (hover: hover) and (pointer: fine) { .a:hover { color: red; } }").length, 0);
  // Nested deeper than the old regular expression could read, and still inside the media query.
  assert.equal(hoverOutsideMedia("@media (hover: hover) { @supports (display: grid) { .a:hover { color: red; } } }").length, 0);
  // A different media query is not the hover query.
  assert.equal(hoverOutsideMedia("@media (min-width: 600px) { .a:hover { color: red; } }").length, 1);
  assert.equal(hoverOutsideMedia("@media (hover: none) { .a:hover { color: red; } }").length, 1);
  // A rule after a media block is outside it.
  assert.equal(hoverOutsideMedia("@media (hover: hover) { .a:hover { color: red; } } .b:hover { color: red; }").length, 1);
  // The story-only twin has no :hover and is allowed anywhere.
  assert.equal(hoverOutsideMedia('.a[data-preview="hover"] { color: red; }').length, 0);
  // A comment that mentions :hover is not a rule.
  assert.equal(hoverOutsideMedia("/* .a:hover { } */ .b { color: red; }").length, 0);
  assert.equal(rules("@media (hover: hover) { .a:hover { color: red; } }")[0]?.within.length, 1);
});

test("hover and press never apply to a busy or disabled button, icon button or row link", () => {
  for (const name of ["Button", "IconButton", "RowLink"]) {
    const css = read(path.join(src, "buttons", `${name}.css`));
    const bad = feedbackWithout(css, ['[data-preview="hover"]', '[data-preview="pressed"]', '[aria-busy="true"]']);
    assert.deepEqual(bad, [], `${name}.css: hover or press rules that a busy control still takes`);
    const disabled = feedbackWithout(css, ['[data-preview="hover"]', '[data-preview="pressed"]', '[aria-disabled="true"]']);
    assert.deepEqual(disabled, [], `${name}.css: hover or press rules that a disabled control still takes`);
  }
});

test("every string a component draws itself is a key in the catalogue", () => {
  const seen = new Set();
  for (const file of componentCode.filter((f) => f.endsWith(".tsx"))) {
    for (const m of read(file).matchAll(/(?<![\w.])t\(\s*["']([A-Za-z0-9_.]+)["']/g)) {
      let node = en;
      for (const part of m[1].split(".")) node = node?.[part];
      assert.equal(typeof node, "string", `${rel(file)}: t("${m[1]}") is not in en.json`);
      seen.add(m[1]);
    }
  }
  assert.ok(seen.size >= 40, `only ${seen.size} t() keys found: the pattern no longer matches how components call t()`);
});
