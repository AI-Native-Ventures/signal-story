import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { scanScreenSource } from "./ss-screen-rules.mjs";

const rules = (source) => scanScreenSource("X.tsx", source).map((v) => v.rule);
const has = (source, rule) =>
  assert.ok(rules(source).includes(rule), `expected ${rule} in: ${source}`);
const clean = (source) => assert.deepEqual(rules(source), [], source);

test("a screen that uses the library, tokens and literal layout sizes is clean", () => {
  clean(`import { t } from "@signal-story/i18n";
import { Card } from "@signal-story/ui";
import { useState } from "react";
import type { XVm } from "./X.vm.ts";
const PAGE = { minHeight: 720, maxWidth: 400, gap: 40, padding: "var(--ss-space-32)", marginTop: -40, left: "calc(50% + 240px)" };
const TEXT = { fontSize: "var(--ss-type-admin-meta-size)", fontWeight: "var(--ss-type-admin-meta-weight)", lineHeight: "var(--ss-type-admin-meta-line-height)", color: "var(--ss-color-muted)", borderRadius: "var(--ss-radius-14)", border: "var(--ss-border-hairline)" };
const a = <a href="#again">x</a>;`);
});

test("className, class and Tailwind are refused", () => {
  has(`const a = <div className="p-4" />;`, "no-class");
  has(`const a = <div class="p-4" />;`, "no-class");
  has(`// tailwind\nconst a = "tw-flex";`, "no-tailwind");
});

test("imports only react, the two packages and local files", () => {
  has(`import { Button } from "@/components/ui/button";`, "imports");
  has(`import { x } from "lucide-react";`, "imports");
  has(`import "../harness/screens.ts";`, "imports");
  has(`import clsx from "clsx";`, "imports");
  clean(
    `import { x } from "./Other.tsx";\nimport type { Y } from "./Y.vm.ts";`,
  );
});

test("the shared hooks (src/ss/shared) may be imported from any area, and only a path that really lands there", () => {
  const ss = path.resolve(
    path.dirname(fileURLToPath(import.meta.url)),
    "../../desktop/src/ss",
  );
  const scan = (dirname, spec) =>
    scanScreenSource("X.tsx", `import { x } from "${spec}";`, {
      dir: path.join(ss, dirname),
    }).map((v) => v.rule);
  // The real ones pass, from the folder each really sits in.
  assert.deepEqual(scan("screens", "../shared/useSyncedState.ts"), []);
  assert.deepEqual(
    scan("browser/rules", "../../shared/useCommittedValue.ts"),
    [],
  );
  assert.deepEqual(
    scan("agents/problem", "../../shared/useGuardedAction.ts"),
    [],
  );
  // The same words from the wrong folder land somewhere else (agents/shared, outside src/ss), so they are refused.
  assert.deepEqual(scan("agents/problem", "../shared/x.ts"), ["imports"]);
  assert.deepEqual(scan("screens", "../../../../shared/x.ts"), ["imports"]);
  // Only a .ts file directly in shared, and never without knowing where the importing file is.
  assert.deepEqual(scan("screens", "../shared/Thing.tsx"), ["imports"]);
  assert.deepEqual(scan("screens", "../shared/deeper/x.ts"), ["imports"]);
  assert.deepEqual(scan("screens", "../data/fixtures.ts"), ["imports"]);
  assert.deepEqual(scan("browser", "../browser/useThing.ts"), ["imports"]);
  assert.deepEqual(rules(`import { x } from "../shared/x.ts";`), ["imports"]);
});

test("literal colours are refused: hex, rgb, hsl, named", () => {
  has(`const s = { background: "#FAFAFB" };`, "no-colour");
  has(`const s = { color: "rgba(0,0,0,0.5)" };`, "no-colour");
  has(`const s = { color: "hsl(10 20% 30%)" };`, "no-colour");
  has(`const s = { color: "red" };`, "no-colour");
  has(`const s = { border: "1px solid black" };`, "no-colour");
  clean(
    `const s = { color: "var(--ss-color-ink)", background: "transparent", border: "none" };`,
  );
});

test("literal type and shape values are refused: size, weight, line height, tracking, radius, shadow, font", () => {
  has(`const s = { fontSize: 15 };`, "no-literal-style");
  has(`const s = { fontSize: "15px" };`, "no-literal-style");
  has(`const s = { fontWeight: 700 };`, "no-literal-style");
  has(`const s = { fontWeight: "bold" };`, "no-literal-style");
  has(`const s = { lineHeight: "22px" };`, "no-literal-style");
  has(`const s = { letterSpacing: "0.06em" };`, "no-literal-style");
  has(`const s = { borderRadius: 14 };`, "no-literal-style");
  has(`const s = { borderTopLeftRadius: "4px" };`, "no-literal-style");
  has(
    `const s = { boxShadow: "0 1px 2px var(--ss-color-ink)" };`,
    "no-literal-style",
  );
  has(`const s = "font-size: 14px";`, "no-literal-style");
  has(`const s = { font: "700 15px DM Sans" };`, "no-literal-style");
  clean(
    `const s = { fontSize: "var(--ss-type-h1-admin-size)", fontWeight: weight, lineHeight: "normal", borderRadius: "var(--ss-radius-14)", fontFamily: "var(--ss-font-text)" };`,
  );
});

test("comments are not scanned", () => {
  clean(
    `// the board uses #FAFAFB and fontSize: 15 here\n/* color: red; className="x" */\nconst a = 1;`,
  );
});

test("every real screen under desktop/src/ss/screens passes the scan", () => {
  const dir = path.resolve(
    path.dirname(fileURLToPath(import.meta.url)),
    "../../desktop/src/ss/screens",
  );
  const problems = [];
  for (const file of readdirSync(dir).filter((f) => /\.(tsx|ts)$/.test(f))) {
    for (const v of scanScreenSource(
      file,
      readFileSync(path.join(dir, file), "utf8"),
      { dir },
    )) {
      problems.push(`${file}:${v.line} ${v.rule}: ${v.message}`);
    }
  }
  assert.deepEqual(problems, []);
});

// Strings (R42): a screen reads only its own per-screen file and its surface's common file.
const keyRules = (file, source, keys) =>
  scanScreenSource(file, source, { keys }).map((v) => `${v.rule}: ${v.message}`);
const CLIENT = { surface: "client" };

test("the own file name of a screen is its file name in kebab case", async () => {
  const { ownFileName } = await import("./ss-screen-rules.mjs");
  assert.equal(ownFileName("Terms.tsx"), "terms");
  assert.equal(ownFileName("AddLead.tsx"), "add-lead");
  assert.equal(ownFileName("src/screens/DiscoveryHome.tsx"), "discovery-home");
  assert.equal(ownFileName("SignIn.vm.ts"), "sign-in");
});

test("a client screen may read its own file and the client common file", () => {
  assert.deepEqual(
    keyRules("Terms.tsx", `const a = t("client.terms.title") + t(\`client.terms.points.\${id}\`, v) + t("client.common.back");`, CLIENT),
    [],
  );
  assert.deepEqual(keyRules("AddLead.tsx", `t("admin.add-lead.title")`, { surface: "admin" }), []);
});

test("another screen's file is refused", () => {
  const out = keyRules("Terms.tsx", `t("client.plans.title")`, CLIENT);
  assert.equal(out.length, 1);
  assert.match(out[0], /foreign-key: .*another screen's strings/);
  assert.match(out[0], /client\.terms\./);
});

test("the other surface is refused: admin.* in a client screen, client.* in an admin screen", () => {
  assert.match(keyRules("Terms.tsx", `t("admin.add-lead.title")`, CLIENT)[0], /other surface/);
  assert.match(keyRules("AddLead.tsx", `t("client.terms.title")`, { surface: "admin" })[0], /other surface/);
});

test("an entrepreneur screen reads entrepreneur.<own file> and entrepreneur.common, and no other surface", () => {
  const E = { surface: "entrepreneur" };
  assert.deepEqual(
    keyRules("ApplyForm.tsx", `t("entrepreneur.apply-form.title") + t("entrepreneur.common.back")`, E),
    [],
  );
  assert.match(keyRules("ApplyForm.tsx", `t("entrepreneur.calls.title")`, E)[0], /another screen's strings/);
  assert.match(keyRules("ApplyForm.tsx", `t("client.terms.title")`, E)[0], /other surface/);
  assert.match(keyRules("ApplyForm.tsx", `t("admin.add-lead.title")`, E)[0], /other surface/);
  assert.match(keyRules("Terms.tsx", `t("entrepreneur.apply-form.title")`, CLIENT)[0], /other surface/);
  assert.match(keyRules("ApplyForm.tsx", `t("addLead.title")`, E)[0], /global en\.json/);
});

test("the old global en.json is refused in a screen", () => {
  assert.match(keyRules("Terms.tsx", `t("addLead.title")`, CLIENT)[0], /global en\.json/);
});

test("a prefix that only looks like the own file is refused (client.terms-extra, client.termsx)", () => {
  assert.equal(keyRules("Terms.tsx", `t("client.terms-extra.title")`, CLIENT).length, 1);
  assert.equal(keyRules("Terms.tsx", `t("client.termsx.title")`, CLIENT).length, 1);
});

test("a client screen's key must be a literal the scan can read", () => {
  assert.match(keyRules("Terms.tsx", `const k = "client.terms.title"; t(k)`, CLIENT)[0], /literal-key/);
  assert.deepEqual(keyRules("Terms.tsx", `t(k)`, { surface: "client", legacyKeys: true }), []);
});

test("legacyKeys lets the un-prefixed en.json keys of the first desktop screens through, never another screen's file", () => {
  const admin = { surface: "admin", legacyKeys: true };
  assert.deepEqual(keyRules("AddLead.tsx", `t("addLead.title")`, admin), []);
  assert.equal(keyRules("AddLead.tsx", `t("admin.leads.title")`, admin).length, 1);
  assert.equal(keyRules("AddLead.tsx", `t("client.terms.title")`, admin).length, 1);
});

test("calls that are not t() are not read (format(, text(), split(, it()", () => {
  assert.deepEqual(keyRules("Terms.tsx", `format("x"); text("z"); const split = it("w"); const a = list.concat("q");`, CLIENT), []);
});

test("a call spelled t (, with a line break before the paren, is read like t(", () => {
  for (const call of [`t ("admin.leads.title")`, `t\n("admin.leads.title")`]) {
    const out = keyRules("Terms.tsx", call, CLIENT);
    assert.equal(out.length, 1, `${JSON.stringify(call)} -> ${out.join(" | ")}`);
    assert.match(out[0], /foreign-key/);
  }
  assert.deepEqual(keyRules("Terms.tsx", `t ("client.terms.title"); t\n("client.common.back")`, CLIENT), []);
  assert.match(keyRules("Terms.tsx", `t (key)`, CLIENT)[0], /literal-key/);
});

test("t?.(k), i18n.t(k) and x.y.t(k) are refused as a reference to t, and their key is still read", () => {
  for (const call of [
    `t?.("client.terms.title")`,
    `t?. ("client.terms.title")`,
    `i18n.t("client.terms.title")`,
    `window.i18n.t("client.terms.title")`,
  ]) {
    const out = keyRules("Terms.tsx", call, CLIENT);
    assert.ok(out.some((m) => m.startsWith("i18n-ref")), `${call} -> ${out.join(" | ")}`);
  }
  assert.ok(keyRules("Terms.tsx", `i18n.t("admin.leads.title")`, CLIENT).some((m) => m.startsWith("foreign-key")));
  assert.ok(keyRules("Terms.tsx", `t?.(key)`, CLIENT).some((m) => m.startsWith("literal-key")));
});

test("t is only ever called directly: every other way to hold or use it is refused (one case per spelling)", () => {
  const refused = {
    "bare t passed as a value": `items.map(t);`,
    "t passed to a function": `render(t, "client.terms.title");`,
    "t in a call list": `use(a, t);`,
    "(0, t)(k)": `(0, t)("client.terms.title");`,
    "t.call": `t.call(null, "client.terms.title");`,
    "t.apply": `t.apply(null, ["client.terms.title"]);`,
    "t.bind": `const f = t.bind(null);`,
    "[t][0]": `[t][0]("client.terms.title");`,
    "cond ? t : t": `const f = cond ? t : t;`,
    "t as Fn": `const f = t as Fn;`,
    "parenthesised alias": `const f = (t);`,
    "object value shorthand": `const o = { t };`,
    "object key t": `const o = { t: 1 };`,
    "x.t read as a property": `const f = i18n.t;`,
    "a parameter named t": `const f = (t) => t("client.terms.title");`,
    "export from the package": `export { t as tt } from "@signal-story/i18n";`,
    "typeof t": `type F = typeof t;`,
  };
  for (const [name, source] of Object.entries(refused)) {
    const out = keyRules("Terms.tsx", source, CLIENT);
    assert.ok(out.some((m) => m.startsWith("i18n-ref") || m.startsWith("i18n-import")), `${name}: ${source} -> ${out.join(" | ")}`);
  }
});

test("the direct call stays clean, and the word t inside a string, a template or a comment is not a reference", () => {
  const clean = [
    `const a = t("client.terms.title");`,
    `const a = t("client.terms.points.price", { price: p });`,
    "const a = t(`client.terms.points.${id}`, { price });",
    `const s = "it's t, not t"; const u = 'don\\'t'; const a = t("client.common.back");`,
    "const s = `t ${t(\"client.terms.title\")} t`;",
    `// t is the translation function\nconst a = t("client.terms.title");`,
    `const a = [t("client.terms.title"), t("client.terms.intro")];`,
    `const a = cond ? t("client.terms.title") : t("client.terms.intro");`,
    `const sept = 1; const t2 = 2; const at = 3; const x = at + t2;`,
  ];
  for (const source of clean) assert.deepEqual(keyRules("Terms.tsx", source, CLIENT), [], source);
});

test("t must be imported as plain { t }: an alias, a default or namespace import, other names are refused", () => {
  const ok = keyRules("Terms.tsx", `import { t } from "@signal-story/i18n";`, CLIENT);
  assert.deepEqual(ok, []);
  for (const line of [
    `import { t as tr } from "@signal-story/i18n";`,
    `import { t, t as tr } from "@signal-story/i18n";`,
    `import { t as t } from "@signal-story/i18n";`,
    `import * as i18n from "@signal-story/i18n";`,
    `import i18n from "@signal-story/i18n";`,
    `import { t, other } from "@signal-story/i18n";`,
    `import type { t } from "@signal-story/i18n";`,
  ]) {
    const out = keyRules("Terms.tsx", line, CLIENT);
    assert.ok(out.some((m) => m.startsWith("i18n-import")), `${line} -> ${out.join(" | ")}`);
  }
});

test("t is not renamed by destructuring or copied to another name", () => {
  for (const line of [
    `const { t: tr } = i18n;`,
    `const { a, t: tr, b } = useStrings();`,
    `const tr = t;`,
    `const tr = i18n.t;`,
  ]) {
    const out = keyRules("Terms.tsx", line, CLIENT);
    assert.ok(out.some((m) => m.startsWith("i18n-import")), `${line} -> ${out.join(" | ")}`);
  }
  assert.deepEqual(keyRules("Terms.tsx", `const title = t("client.terms.title");`, CLIENT), []);
});
