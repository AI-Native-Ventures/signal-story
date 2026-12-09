import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const fieldsDir = path.join(root, "src", "fields");
const read = (file) => readFileSync(file, "utf8");
const cssFiles = readdirSync(fieldsDir)
  .filter((f) => f.endsWith(".css"))
  .map((f) => path.join(fieldsDir, f));
const tokensCss = read(path.join(root, "src", "tokens", "tokens.css"));

const sourceFiles = [
  ...readdirSync(fieldsDir).map((f) => path.join(fieldsDir, f)),
  ...readdirSync(path.join(root, "gallery", "stories"))
    .filter((f) => f.startsWith("fields"))
    .map((f) => path.join(root, "gallery", "stories", f)),
  path.join(root, "test", "fields.spec.ts"),
  path.join(root, "test", "fields.test.mjs"),
];

test("field CSS has no raw hex colours and no px font sizes", () => {
  assert.ok(cssFiles.length >= 9);
  for (const file of cssFiles) {
    const text = read(file).replace(/\/\*[\s\S]*?\*\//g, "");
    assert.doesNotMatch(text, /#[0-9a-fA-F]{3,8}\b/, `${file} has a raw hex colour`);
    assert.doesNotMatch(text, /font(-size)?\s*:[^;]*\d+(\.\d+)?px/, `${file} has a px font size`);
    assert.doesNotMatch(text, /rgba?\(/, `${file} has a raw colour function`);
  }
});

test("field CSS is light only", () => {
  for (const file of cssFiles) assert.doesNotMatch(read(file), /prefers-color-scheme/, file);
});

test("every --ss- variable the field CSS reads exists in tokens.css or is set by the field CSS itself", () => {
  const own = new Set();
  for (const file of cssFiles) for (const m of read(file).matchAll(/(--ss-[a-z0-9-]+)\s*:/g)) own.add(m[1]);
  for (const file of cssFiles) {
    for (const m of read(file).matchAll(/var\((--ss-[a-z0-9-]+)/g)) {
      const name = m[1];
      assert.ok(own.has(name) || tokensCss.includes(`  ${name}:`), `${path.basename(file)} reads ${name}, which is not defined`);
    }
  }
});

test("no em-dashes in the fields family", () => {
  for (const file of sourceFiles) assert.ok(!read(file).includes(String.fromCharCode(0x2014)), `${file} has an em-dash`);
});

test("components do not import CSS (the gallery loads src/**/*.css)", () => {
  for (const f of readdirSync(fieldsDir).filter((n) => n.endsWith(".tsx"))) {
    assert.doesNotMatch(read(path.join(fieldsDir, f)), /import\s+["'][^"']+\.css["']/, f);
  }
});

test("fields have no spinner of their own: no keyframes or time literal in the CSS, the shared Spinner in the markup", () => {
  for (const file of cssFiles) {
    const text = read(file).replace(/\/\*[\s\S]*?\*\//g, "");
    assert.doesNotMatch(text, /@keyframes|animation\s*:|\d(\.\d+)?m?s\b/, `${path.basename(file)} animates or has a time literal`);
  }
  const search = read(path.join(fieldsDir, "SearchField.tsx"));
  assert.match(search, /import \{ Spinner \} from "\.\.\/buttons\/Spinner\.tsx"/);
  assert.doesNotMatch(read(path.join(fieldsDir, "FieldShell.tsx")), /spinner/i);
});

test("every field style sheet gets its placeholder colour from the token, and the token is #6A6A75", () => {
  assert.match(tokensCss, /--ss-color-placeholder: #6A6A75;/);
  const shell = read(path.join(fieldsDir, "field-shell.css"));
  const rule = shell.match(/([^{}]*::placeholder[^{}]*)\{([^}]*)\}/);
  assert.ok(rule, "field-shell.css has a ::placeholder rule");
  for (const klass of [".ss-text-field", ".ss-number-field", ".ss-text-area", ".ss-search-field__input", ".ss-phone-field", ".ss-chat-input"]) {
    assert.ok(rule[1].includes(`${klass}::placeholder`), `${klass} has the shared placeholder rule`);
  }
  assert.match(rule[2], /color: var\(--ss-color-placeholder\)/);
  // No other field style sheet sets its own placeholder colour, or leaves the browser's.
  for (const file of cssFiles.filter((f) => !f.endsWith("field-shell.css"))) {
    assert.doesNotMatch(read(file), /::placeholder/, `${path.basename(file)} has its own placeholder rule`);
    assert.doesNotMatch(read(file), /keeps the browser colour/, `${path.basename(file)} keeps the browser placeholder`);
  }
});

test("the search field leaves the browser's 2px input padding out at every size", () => {
  const css = read(path.join(fieldsDir, "search-field.css")).replace(/\/\*[\s\S]*?\*\//g, "");
  assert.doesNotMatch(css, /padding:\s*0 var\(--ss-space-2\)/);
  assert.doesNotMatch(css, /:not\(\[data-size="36"\]\) \.ss-search-field__input/);
});

test("SearchField trailingLive makes the trailing text a polite status that stays in the page while empty", () => {
  const search = read(path.join(fieldsDir, "SearchField.tsx"));
  assert.match(search, /trailingLive\?: boolean/);
  assert.match(search, /role=\{trailingLive \? "status" : undefined\}/);
  assert.match(search, /trailingText \|\| trailingLive/);
  const css = read(path.join(fieldsDir, "search-field.css"));
  assert.match(css, /\.ss-search-field__trailing:empty\s*\{\s*position: absolute;/);
});
