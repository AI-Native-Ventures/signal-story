import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

// Button `softDisabled`: announced as disabled and click-blocked, but keeps the ready look. The look is the CSS rule for
// `[aria-disabled="true"]`, so the rule must leave `[data-soft-disabled="true"]` out. The behaviour in a page is covered by
// desktop/src/ss/screens/Needs.test.mjs (attribute, no call) and by the admin/Needs board check (the ready look, in pixels).

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "src", "buttons");
const tsx = readFileSync(path.join(root, "Button.tsx"), "utf8");
const css = readFileSync(path.join(root, "Button.css"), "utf8");

test("a soft disabled button sets aria-disabled and a data hook, and blocks the click", () => {
  assert.match(tsx, /const soft = softDisabled && !disabled;/);
  assert.match(tsx, /const blocked = disabled \|\| soft \|\| loading;/);
  assert.match(tsx, /"aria-disabled": disabled \|\| soft \? true : undefined/);
  assert.match(tsx, /"data-soft-disabled": soft \? "true" : undefined/);
});

test("the disabled look skips a soft disabled button", () => {
  assert.match(css, /\.ss-button\[aria-disabled="true"\]:not\(\[data-soft-disabled="true"\]\) \{/);
});
