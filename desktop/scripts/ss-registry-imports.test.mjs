// The registry scan fails closed (ss-registry.mjs): every way a file can ride in through an import is followed or is an
// error that names the file and line. Throwaway repo roots, so nothing in the real tree is touched.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, test } from "node:test";
import { checkRegisteredScreens, readImports } from "./ss-registry.mjs";

const roots = [];
function repoWith(files, parent = "") {
  const top = mkdtempSync(path.join(tmpdir(), "ss-registry-imports-"));
  roots.push(top);
  const root = path.join(top, parent);
  for (const [name, text] of Object.entries(files)) {
    const file = path.join(root, name);
    mkdirSync(path.dirname(file), { recursive: true });
    writeFileSync(file, text);
  }
  return root;
}
afterEach(() => {
  for (const r of roots.splice(0)) rmSync(r, { recursive: true, force: true });
});

const DIR = "desktop/src/ss/agents/thing";
const GOOD = `import { t } from "@signal-story/i18n";
export function ThingScreen() {
  return <div style={{ color: "var(--ss-color-ink)" }}>{t("x")}</div>;
}
`;
const RED = 'export const Red = () => <div style={{ color: "#ff0000" }} />;\n';
const VM = "export type ThingVm = { a: 1 };\n";
const ENTRY = {
  key: "admin/Thing",
  file: "ThingScreen",
  dir: DIR,
  component: "ThingScreen",
};

const screenImporting = (importLine, extra = {}, parent = "") =>
  repoWith(
    {
      [`${DIR}/ThingScreen.tsx`]: `${importLine}\n${GOOD}`,
      [`${DIR}/ThingScreen.vm.ts`]: VM,
      ...extra,
    },
    parent,
  );
const problemsOf = (root) => checkRegisteredScreens([ENTRY], root);
const text = (problems) => problems.join("\n");

test("readImports reads every static form and nothing from comments", () => {
  const { specs, unresolved } = readImports(
    [
      'import a from "./A.ts";',
      "import type { B } from './B.ts';",
      'import "./C.ts";',
      'export * from "./D.ts";',
      'export { e } from "./E.ts";',
      "const f = () => import('./F.ts');",
      "// import(`./G.ts`) and require('./H.ts') are only a comment",
    ].join("\n"),
  );
  assert.deepEqual(specs.map((s) => s.spec).sort(), [
    "./A.ts",
    "./B.ts",
    "./C.ts",
    "./D.ts",
    "./E.ts",
    "./F.ts",
  ]);
  assert.deepEqual(unresolved, []);
});

test("a side-effect import is followed like any other", () => {
  const root = screenImporting('import "./Side.ts";', {
    [`${DIR}/Side.ts`]: RED,
  });
  const problems = problemsOf(root);
  assert.ok(
    problems.some((p) => p.includes("Side.ts") && /colour/i.test(p)),
    text(problems),
  );
});

test("a static import with a plain string literal is followed, and so is a re-export", () => {
  const lazy = screenImporting("const lazy = () => import('./Lazy.ts');", {
    [`${DIR}/Lazy.ts`]: RED,
  });
  assert.ok(problemsOf(lazy).some((p) => p.includes("Lazy.ts")));
  const reexport = screenImporting('export * from "./Re.ts";', {
    [`${DIR}/Re.ts`]: RED,
  });
  assert.ok(problemsOf(reexport).some((p) => p.includes("Re.ts")));
});

test("importing a test file is a scan error", () => {
  for (const name of ["Helper.test.ts", "Helper.test.tsx", "Helper.spec.ts"]) {
    const root = screenImporting(`import { x } from "./${name}";`, {
      [`${DIR}/${name}`]: "export const x = 1;\n",
    });
    assert.ok(
      problemsOf(root).some((p) => /test file/.test(p) && p.includes(name)),
      `${name}: ${text(problemsOf(root))}`,
    );
  }
  // Named without its extension.
  const bare = screenImporting('import { x } from "./Bare.test";', {
    [`${DIR}/Bare.test.ts`]: "export const x = 1;\n",
  });
  assert.ok(problemsOf(bare).some((p) => /test file/.test(p)));
});

test("a followed file importing a test file is a scan error naming that file and line", () => {
  const root = screenImporting('import { y } from "./Mid.ts";', {
    [`${DIR}/Mid.ts`]:
      'import { x } from "./Mid.test.ts";\nexport const y = x;\n',
    [`${DIR}/Mid.test.ts`]: "export const x = 1;\n",
  });
  assert.ok(
    problemsOf(root).some(
      (p) => p.includes("agents/thing/Mid.ts:1") && /test file/.test(p),
    ),
    text(problemsOf(root)),
  );
});

test("an import form the scan cannot follow is an error naming the file and line", () => {
  const cases = {
    "a backtick import": "const a = () => import(`./Tick.ts`);",
    "a variable import": "const n = './Tick.ts';\nconst a = () => import(n);",
    "a computed import": "const a = () => import('./T' + 'ick.ts');",
    require: "const a = require('./Tick.ts');",
    "import.meta.glob": "const a = import.meta.glob('./*.ts');",
  };
  for (const [what, code] of Object.entries(cases)) {
    const problems = problemsOf(
      screenImporting(code, { [`${DIR}/Tick.ts`]: RED }),
    );
    assert.ok(
      problems.some(
        (p) =>
          p.startsWith("desktop/src/ss/agents/thing/ThingScreen.tsx:") &&
          p.includes(" imports:"),
      ),
      `${what}: ${text(problems)}`,
    );
  }
});

test("the line number is the line of the import", () => {
  const root = screenImporting(
    "const n = './Tick.ts';\nconst a = () => import(n);",
  );
  assert.ok(
    problemsOf(root).some((p) => p.includes("ThingScreen.tsx:2 imports:")),
    text(problemsOf(root)),
  );
});

test("an unfollowable import in a followed file is an error there", () => {
  const root = screenImporting('import { z } from "./Mid.ts";', {
    [`${DIR}/Mid.ts`]: "export const z = require('./Tick.ts');\n",
  });
  assert.ok(
    problemsOf(root).some((p) => p.includes("agents/thing/Mid.ts:1 imports:")),
    text(problemsOf(root)),
  );
});

test("a relative import that does not resolve to a .ts or .tsx file is an error, not a skip", () => {
  const root = screenImporting('import "./Missing.ts";');
  assert.ok(
    problemsOf(root).some(
      (p) => p.includes('"./Missing.ts"') && /resolve/.test(p),
    ),
    text(problemsOf(root)),
  );
});

test("a comment that names an import form is not an error", () => {
  const root = screenImporting(
    "// the loader uses import(n) and require(x), not here\n/* import `y` */",
  );
  assert.deepEqual(problemsOf(root), []);
});

test("the data and harness exclusions look at the path inside desktop/src/ss, not where the repo sits on disk", () => {
  // A checkout under a folder called data (or harness): imports are still followed and the colour is still found.
  for (const parent of ["data", "harness", "data/ci/harness"]) {
    const root = screenImporting(
      'import { Red } from "./Side.ts";',
      { [`${DIR}/Side.ts`]: RED },
      parent,
    );
    const problems = problemsOf(root);
    assert.ok(
      problems.some((p) => p.includes("Side.ts") && /colour/i.test(p)),
      `repo under ${parent}: ${text(problems)}`,
    );
  }
  // A real data folder inside desktop/src/ss is still refused, also when the repo sits under a folder called data.
  const inside = screenImporting(
    'import { Red } from "../data/Side.ts";',
    { "desktop/src/ss/agents/data/Side.ts": RED },
    "data",
  );
  assert.ok(
    problemsOf(inside).some((p) => /imports/.test(p)),
    text(problemsOf(inside)),
  );
});
