import assert from "node:assert/strict";
import { readFileSync, readdirSync, statSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { isPlainLeftClick, linkProps, navigateClick } from "../src/buttons/link.ts";

// The shared link helper (src/buttons/link.ts): one disabled link everywhere, and modified clicks left to the browser.
// The 11 sites are exercised in a browser by test/links.spec.ts; this file is the helper's own contract and a check that no
// component builds its own disabled link again.

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const click = (init = {}) => ({
  button: 0,
  metaKey: false,
  ctrlKey: false,
  shiftKey: false,
  altKey: false,
  defaultPrevented: false,
  propagationStopped: false,
  preventDefault() {
    this.defaultPrevented = true;
  },
  stopPropagation() {
    this.propagationStopped = true;
  },
  ...init,
});

test("a plain left click is plain; Cmd, Ctrl, Shift, Alt and the middle button are not", () => {
  assert.equal(isPlainLeftClick(click()), true);
  assert.equal(isPlainLeftClick(click({ metaKey: true })), false);
  assert.equal(isPlainLeftClick(click({ ctrlKey: true })), false);
  assert.equal(isPlainLeftClick(click({ shiftKey: true })), false);
  assert.equal(isPlainLeftClick(click({ altKey: true })), false);
  assert.equal(isPlainLeftClick(click({ button: 1 })), false);
  assert.equal(isPlainLeftClick(click({ button: 2 })), false);
});

test("navigateClick calls onNavigate for a plain click and leaves a modified click to the browser", () => {
  const seen = [];
  const handler = navigateClick("agents", (id, event) => seen.push([id, event]));
  const plain = click();
  handler(plain);
  assert.equal(seen.length, 1);
  assert.equal(seen[0][0], "agents");
  for (const init of [{ metaKey: true }, { ctrlKey: true }, { shiftKey: true }, { button: 1 }]) {
    const modified = click(init);
    handler(modified);
    assert.equal(modified.defaultPrevented, false, JSON.stringify(init));
  }
  assert.equal(seen.length, 1, "no modified click reached onNavigate");
  // No handler at all is fine.
  navigateClick("x", undefined)(click());
});

test("an enabled link keeps its href and passes the raw click on without touching it", () => {
  const got = [];
  const props = linkProps({ href: "#a", disabled: false, onClick: (e) => got.push(e) });
  assert.equal(props.href, "#a");
  assert.equal(props.role, undefined);
  assert.equal(props.tabIndex, undefined);
  assert.equal(props["aria-disabled"], undefined);
  assert.equal(props.onKeyDown, undefined);
  for (const init of [{}, { metaKey: true }, { ctrlKey: true }, { shiftKey: true }]) {
    const event = click(init);
    props.onClick(event);
    assert.equal(event.defaultPrevented, false, `${JSON.stringify(init)} is not prevented by the component`);
  }
  assert.equal(got.length, 4);
});

test("a disabled link has no href but is a focusable link that does nothing", () => {
  let calls = 0;
  const props = linkProps({ href: "#a", disabled: true, onClick: () => calls++ });
  assert.equal(props.href, undefined);
  assert.equal(props.role, "link");
  assert.equal(props["aria-disabled"], true);
  assert.equal(props.tabIndex, 0);
  const event = click();
  props.onClick(event);
  assert.equal(event.defaultPrevented, true);
  assert.equal(event.propagationStopped, true);
  const enter = { key: "Enter", defaultPrevented: false, preventDefault() { this.defaultPrevented = true; } };
  props.onKeyDown(enter);
  assert.equal(enter.defaultPrevented, true, "Enter does nothing");
  assert.equal(calls, 0, "the consumer's handler never runs");
});

test("a busy link keeps its href but swallows clicks (blocked is not disabled)", () => {
  let calls = 0;
  const props = linkProps({ href: "#a", disabled: false, blocked: true, onClick: () => calls++ });
  assert.equal(props.href, "#a");
  assert.equal(props["aria-disabled"], undefined);
  const event = click();
  props.onClick(event);
  assert.equal(event.defaultPrevented, true);
  assert.equal(calls, 0);
});

// ---- no component builds its own disabled link ----

function* files(dir) {
  for (const name of readdirSync(dir)) {
    const full = path.join(dir, name);
    if (statSync(full).isDirectory()) yield* files(full);
    else if (name.endsWith(".tsx")) yield full;
  }
}

test("every anchor that can be disabled gets its attributes from linkProps", () => {
  const offenders = [];
  for (const file of files(path.join(root, "src"))) {
    const text = readFileSync(file, "utf8");
    // The old per-component pattern: href dropped by hand when disabled.
    if (/href=\{[^}]*\bdisabled\b[^}]*\?\s*undefined/.test(text) || /href=\{unavailable \? undefined/.test(text)) {
      offenders.push(path.relative(root, file));
    }
  }
  assert.deepEqual(offenders, [], "these build their own disabled link; use linkProps from src/buttons/link.ts");
  const sites = [
    "buttons/Button.tsx",
    "buttons/IconButton.tsx",
    "buttons/TextLink.tsx",
    "buttons/RowLink.tsx",
    "buttons/CardLink.tsx",
    "lists/ListRow.tsx",
    "shells/NavItem.tsx",
    "shells/SubNav.tsx",
    "shells/TabBar.tsx",
    "shells/UnderlineTabs.tsx",
    "choices/MonthTile.tsx",
  ];
  for (const site of sites) {
    assert.match(readFileSync(path.join(root, "src", site), "utf8"), /linkProps\(/, `${site} does not use linkProps`);
  }
});

test("every onNavigate prop goes through navigateClick", () => {
  for (const file of ["shells/AdminNav.tsx", "shells/PillNav.tsx", "shells/SubNav.tsx", "shells/TabBar.tsx", "shells/UnderlineTabs.tsx"]) {
    const text = readFileSync(path.join(root, "src", file), "utf8");
    assert.match(text, /navigateClick\(/, `${file} calls onNavigate by hand`);
    assert.doesNotMatch(text, /onNavigate\?\.\(/, `${file} calls onNavigate without navigateClick`);
  }
});
