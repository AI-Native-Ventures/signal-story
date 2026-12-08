import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const shellsDir = path.join(root, "src", "shells");
const read = (file) => readFileSync(file, "utf8");
const cssFiles = [
  ...readdirSync(shellsDir)
    .filter((f) => f.endsWith(".css"))
    .map((f) => path.join(shellsDir, f)),
  // The count pill is a status component, drawn by the nav: it follows the same rules.
  path.join(root, "src", "status", "count.css"),
];
const tsxFiles = [
  ...readdirSync(shellsDir)
    .filter((f) => f.endsWith(".tsx"))
    .map((f) => path.join(shellsDir, f)),
  path.join(root, "src", "status", "Count.tsx"),
];
const tokensCss = read(path.join(root, "src", "tokens", "tokens.css"));
const en = JSON.parse(read(path.join(root, "..", "i18n", "locales", "en.json")));

const sourceFiles = [
  ...readdirSync(shellsDir).map((f) => path.join(shellsDir, f)),
  path.join(root, "src", "status", "Count.tsx"),
  path.join(root, "src", "status", "count.css"),
  path.join(root, "gallery", "stories", "shells.stories.tsx"),
  path.join(root, "test", "shells.spec.ts"),
  path.join(root, "test", "shells.test.mjs"),
];

test("shell CSS has no raw hex colours, colour functions or px font sizes", () => {
  assert.ok(cssFiles.length >= 9);
  for (const file of cssFiles) {
    const text = read(file).replace(/\/\*[\s\S]*?\*\//g, "");
    assert.doesNotMatch(text, /#[0-9a-fA-F]{3,8}\b/, `${file} has a raw hex colour`);
    assert.doesNotMatch(text, /rgba?\(/, `${file} has a raw colour function`);
    assert.doesNotMatch(text, /font(-size)?\s*:[^;]*\d+(\.\d+)?px/, `${file} has a px font size`);
  }
});

test("shell CSS is light only", () => {
  for (const file of cssFiles) assert.doesNotMatch(read(file), /prefers-color-scheme/, file);
});

test("every --ss- variable the shell CSS reads exists in tokens.css", () => {
  for (const file of cssFiles) {
    for (const m of read(file).matchAll(/var\((--ss-[a-z0-9-]+)/g)) {
      assert.ok(tokensCss.includes(`  ${m[1]}:`), `${path.basename(file)} reads ${m[1]}, which is not defined`);
    }
  }
});

test("every real :hover rule sits inside @media (hover: hover)", () => {
  for (const file of cssFiles) {
    const text = read(file).replace(/\/\*[\s\S]*?\*\//g, "");
    // Remove each @media (hover: hover) { ... } block (one nesting level), then no :hover may remain.
    const outside = text.replace(/@media \(hover: hover\) \{(?:[^{}]|\{[^{}]*\})*\}/g, "");
    assert.doesNotMatch(outside, /:hover/, `${path.basename(file)} has a :hover rule outside the hover media query`);
  }
});

test("hover and press rules skip the current and the disabled item", () => {
  for (const file of cssFiles.filter((f) => /nav-item|sub-nav|underline|tab-bar/.test(f))) {
    const text = read(file).replace(/\/\*[\s\S]*?\*\//g, "");
    for (const m of text.matchAll(/([^{}]*:(?:hover|active)[^{}]*)\{/g)) {
      assert.match(m[1], /:not\(\[aria-disabled="true"\], \[aria-current="page"\]\)/, `${path.basename(file)}: ${m[1].trim()}`);
    }
  }
});

test("no em-dashes in the shells family", () => {
  for (const file of sourceFiles) assert.ok(!read(file).includes(String.fromCharCode(0x2014)), `${file} has an em-dash`);
});

test("components do not import CSS (the gallery loads src/**/*.css)", () => {
  for (const file of tsxFiles) assert.doesNotMatch(read(file), /import\s+["'][^"']+\.css["']/, file);
});

test("every string the shells draw themselves is in the catalogue", () => {
  const items = ["home", "channels", "pipeline", "needs", "leads", "outreach", "previews", "clients", "requests", "setup", "posts", "revenue", "entrepreneurs", "agents", "settings"];
  for (const id of items) assert.equal(typeof en.shells.adminNav.items[id], "string", `shells.adminNav.items.${id}`);
  for (const id of ["gettingClients", "keepingClients", "runningIt"]) assert.equal(typeof en.shells.adminNav.groups[id], "string", id);
  for (const key of [en.shells.adminNav.label, en.shells.brand.name, en.shells.tabBar.label, en.shells.topBar.back]) {
    assert.equal(typeof key, "string");
  }
  // The count name and the top bar cluster and chat bar names.
  assert.equal(en.shells.adminNav.withCount, "{label}, {count}");
  for (const key of ["account", "alerts", "alertsUnread", "call", "help"]) assert.equal(typeof en.shells.topBar[key], "string", key);
  assert.match(en.shells.topBar.alertsUnread, /\{count\}/);
});

test("the nav owns its count: a counts prop drawn with Count, and no hand-written pill in the stories", () => {
  const nav = read(path.join(shellsDir, "AdminNav.tsx"));
  assert.match(nav, /counts\?: Partial<Record<AdminNavId, number>>/);
  assert.match(nav, /<Count value=/);
  assert.doesNotMatch(nav, /badges/);
  const stories = read(path.join(root, "gallery", "stories", "shells.stories.tsx"));
  assert.doesNotMatch(stories, /8E1B1B|NEEDS_COUNT|borderRadius: 11/i, "the count pill is the Count component, not story markup");
  // The pill is drawn from variables: 22 high, white on the danger fill, the micro type.
  const css = read(path.join(root, "src", "status", "count.css"));
  for (const v of ["--ss-count-22-size", "--ss-color-danger", "--ss-color-surface", "--ss-type-micro-size", "--ss-radius-11", "--ss-space-6"]) {
    assert.ok(css.includes(`var(${v})`), `count.css uses ${v}`);
  }
});

test("the tab bar draws its focus ring inside the item, so the shell cannot clip it", () => {
  const css = read(path.join(shellsDir, "tab-bar.css")).replace(/\/\*[\s\S]*?\*\//g, "");
  assert.match(css, /\.ss-tab-bar__cell > \.ss-tab-bar-item:focus-visible[^{]*\{\s*outline-offset: calc\(-1 \* var\(--ss-focus-ring-width\)\);/);
});

test("the footer layouts are props, not new CSS per screen", () => {
  const footer = read(path.join(shellsDir, "StickyFooter.tsx"));
  for (const prop of ["direction", "gap", "justify", "align"]) assert.match(footer, new RegExp(`${prop}\\?:`), prop);
});

test("components keep literal text out of the markup", () => {
  // JSX text that is not an expression: >Some words< between tags. Chrome text must come from t(key).
  for (const file of tsxFiles) {
    const text = read(file)
      .replace(/\/\*[\s\S]*?\*\//g, "")
      .replace(/\/\/.*$/gm, "");
    assert.doesNotMatch(text, />\s*[A-Za-z][^<>{}=;]*[A-Za-z]\s*</, `${path.basename(file)} has literal text between tags`);
  }
});

test("the nav is the same on every screen: 15 items in 4 groups", () => {
  const nav = read(path.join(shellsDir, "AdminNav.tsx"));
  assert.equal([...nav.matchAll(/\{ id: "/g)].length, 15, "15 item entries");
  assert.equal([...nav.matchAll(/^\s+heading: (?:null|"[A-Za-z]+"),$/gm)].length, 4);
});
