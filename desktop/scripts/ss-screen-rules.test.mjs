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
    "../src/ss",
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

test("every real screen under src/ss/screens passes the scan", () => {
  const dir = path.resolve(
    path.dirname(fileURLToPath(import.meta.url)),
    "../src/ss/screens",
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
