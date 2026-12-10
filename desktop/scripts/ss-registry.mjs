// Reads the screen registry from SOURCE TEXT (desktop/src/ss/harness/screens.ts and every
// desktop/tests/visual/p6/*.screens.ts), so Node tools never need to import JSX and the answers cannot be hidden by the
// runtime merge or sort. Used by the registry tests (screens.test.mjs) and the pixel runner (test-ss-screens.mjs).
//
// One entry per line, in one of two shapes:
//   Phase 1 to 5 (screens.ts):  "admin/X": () => import("../screens/X.tsx").then((m) => m.XScreen),
//   Phase 6 (p6/*.screens.ts):  "admin/X": () => import("../../../src/ss/<folder>/<Name>.tsx").then((m) => m.<Name>Screen),
import { existsSync, readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import {
  lineOf,
  scanScreenSource,
  stripComments,
} from "../../tools/pixel/ss-screen-rules.mjs";

export const SCREENS_SCREENS_DIR = "desktop/src/ss/screens";
export const SCREENS_BASE_SOURCE_FILE = "desktop/src/ss/harness/screens.ts";
const SS_ROOT = "desktop/src/ss";
export const P6_DIR = "desktop/tests/visual/p6";

const ENTRY =
  /^\s*"([a-z]+\/[A-Za-z0-9]+)":\s*\(\)\s*=>\s*import\("((?:\.\.\/)+)(?:src\/ss\/)?([A-Za-z0-9/]+)\.tsx"\)(?:\.then\(\(m\) => m\.([A-Za-z0-9]+)\))?/;

/**
 * The entries of one registry source: the board key, the screen file stem, the folder that holds it (from the repo
 * root, with forward slashes) and the component the line takes. `from` names the file the text came from.
 * @param {string} source
 * @param {string} [from]
 * @returns {{ key: string, file: string, dir: string, component: string | undefined, from?: string }[]}
 */
export function parseRegistry(source, from) {
  const entries = [];
  for (const line of source.split("\n")) {
    const m = ENTRY.exec(line);
    if (!m) continue;
    const [, key, ups, rest, component] = m;
    const isPhase1 = ups === "../" && !line.includes("src/ss/");
    const parts = rest.split("/");
    const file = parts[parts.length - 1];
    const dir = isPhase1
      ? SCREENS_SCREENS_DIR
      : ["desktop/src/ss", ...parts.slice(0, -1)].join("/");
    entries.push({ key, file, dir, component, ...(from ? { from } : {}) });
  }
  return entries;
}

/** Every entry written in the repo: screens.ts first, then each p6 file in name order. */
export function readRegistry(repoRoot) {
  const entries = parseRegistry(
    readFileSync(path.join(repoRoot, SCREENS_BASE_SOURCE_FILE), "utf8"),
    SCREENS_BASE_SOURCE_FILE,
  );
  const p6 = path.join(repoRoot, P6_DIR);
  if (existsSync(p6)) {
    for (const name of readdirSync(p6)
      .filter((f) => f.endsWith(".screens.ts"))
      .sort()) {
      const from = `${P6_DIR}/${name}`;
      entries.push(
        ...parseRegistry(readFileSync(path.join(p6, name), "utf8"), from),
      );
    }
  }
  return entries;
}

/** Keys written more than once across the sources, with every file that wrote them. */
export function duplicateKeys(entries) {
  const seen = new Map();
  for (const e of entries)
    seen.set(e.key, [...(seen.get(e.key) ?? []), e.from]);
  return [...seen].filter(([, froms]) => froms.length > 1);
}

const EXTENSIONS = [".tsx", ".ts"];

/** A relative import specifier resolved to an existing .ts or .tsx file under `root`, or null (css, json, a package). */
function resolveLocal(fromFile, specifier) {
  if (!specifier.startsWith(".")) return null;
  const base = path.resolve(path.dirname(fromFile), specifier);
  const candidates = [
    base,
    ...EXTENSIONS.map((e) => base + e),
    ...EXTENSIONS.map((e) => path.join(base, `index${e}`)),
  ];
  return (
    candidates.find(
      (c) => /\.(tsx|ts)$/.test(c) && existsSync(c) && !c.endsWith(".d.ts"),
    ) ?? null
  );
}

const TEST_FILE = /\.(?:test|spec)(?:\.[A-Za-z]+)?$/;

/**
 * What one file imports, read from its code with comments blanked. `specs` are the static specifiers (`from "x"`,
 * `import "x"` for side effects, `import("x")` with a plain quoted literal). `unresolved` are the forms nobody can follow
 * statically (a backtick or computed `import(...)`, `require(...)`, `import.meta.glob(...)`): they are scan errors, never
 * skipped, so a file cannot be hidden from the scan behind them.
 * @returns {{ specs: { spec: string, line: number }[], unresolved: { line: number, message: string }[] }}
 */
export function readImports(source) {
  const text = stripComments(source);
  const specs = [];
  const unresolved = [];
  for (const m of text.matchAll(/\bfrom\s*(["'])([^"'\n]*)\1/g))
    specs.push({ spec: m[2], line: lineOf(text, m.index) });
  for (const m of text.matchAll(/\bimport\s*(["'])([^"'\n]*)\1/g))
    specs.push({ spec: m[2], line: lineOf(text, m.index) });
  const staticDynamic = new Set();
  for (const m of text.matchAll(/\bimport\s*\(\s*(["'])([^"'\n]*)\1\s*\)/g)) {
    staticDynamic.add(m.index);
    specs.push({ spec: m[2], line: lineOf(text, m.index) });
  }
  for (const m of text.matchAll(/\bimport\s*\(/g)) {
    if (!staticDynamic.has(m.index))
      unresolved.push({
        line: lineOf(text, m.index),
        message:
          "import(...) is not a plain quoted string, so the scan cannot follow it",
      });
  }
  for (const m of text.matchAll(/\brequire\s*\(/g))
    unresolved.push({
      line: lineOf(text, m.index),
      message: "require(...) cannot be followed by the scan, use import",
    });
  for (const m of text.matchAll(/\bimport\.meta\.glob\b/g))
    unresolved.push({
      line: lineOf(text, m.index),
      message: "import.meta.glob cannot be followed by the scan",
    });
  return { specs, unresolved };
}

/**
 * The screen file and every local file it pulls in (named, side-effect and static dynamic imports, and re-exports, all
 * followed), so a colour hidden in a helper is still seen. Fails closed: an import form that cannot be followed, a
 * relative import that does not resolve to a .ts or .tsx file, and an import of a test file are problems, not skips.
 * Files under desktop/src/ss/data and desktop/src/ss/harness are not followed (they are refused by the import rule);
 * that is decided on the path inside desktop/src/ss, never on where the repo happens to sit on disk.
 * @returns {{ files: string[], problems: string[] }}
 */
export function walkScreen(entryFile, repoRoot) {
  const ssRoot = path.join(repoRoot, SS_ROOT);
  const relOf = (f) => path.relative(repoRoot, f).split(path.sep).join("/");
  const seen = new Set();
  const problems = [];
  const queue = [entryFile];
  while (queue.length > 0) {
    const file = queue.pop();
    if (seen.has(file) || !existsSync(file)) continue;
    seen.add(file);
    const { specs, unresolved } = readImports(readFileSync(file, "utf8"));
    for (const u of unresolved)
      problems.push(`${relOf(file)}:${u.line} imports: ${u.message}`);
    for (const { spec, line } of specs) {
      if (!spec.startsWith(".")) continue; // a package: the strict import rule judges it
      const where = `${relOf(file)}:${line} imports:`;
      const next = resolveLocal(file, spec);
      if (TEST_FILE.test(spec) || (next && TEST_FILE.test(next))) {
        problems.push(
          `${where} "${spec}" is a test file, a screen never imports one`,
        );
        continue;
      }
      if (!next) {
        problems.push(
          `${where} "${spec}" does not resolve to a .ts or .tsx file`,
        );
        continue;
      }
      const inside = path.relative(ssRoot, next);
      if (inside.startsWith("..") || path.isAbsolute(inside)) continue;
      if (
        inside
          .split(path.sep)
          .some((part) => part === "data" || part === "harness")
      )
        continue;
      queue.push(next);
    }
  }
  return { files: [...seen].sort(), problems };
}

const hasExport = (source, name) =>
  new RegExp(
    `export\\s+(?:default\\s+)?(?:async\\s+)?(?:function|const|class)\\s+${name}\\b`,
  ).test(source);

/**
 * The rules every registered screen file must keep, wherever it lives: the R23 source scan (no className, Tailwind, Colony
 * imports, literal colours or type values), no em-dash, a view model file beside it, and the named component exported.
 * Returns problem strings; empty means clean.
 * @param {{ key: string, file: string, dir: string, component?: string }[]} entries
 * @param {string} repoRoot
 */
export function checkRegisteredScreens(entries, repoRoot) {
  const problems = [];
  for (const entry of entries) {
    const entryFile = path.join(repoRoot, entry.dir, `${entry.file}.tsx`);
    if (!existsSync(entryFile)) {
      problems.push(`${entry.key}: missing ${entry.dir}/${entry.file}.tsx`);
      continue;
    }
    // A view model beside the screen: X.vm.ts, or for a file named XScreen, X.vm.ts too.
    const stems = [entry.file, entry.file.replace(/Screen$/, "")];
    if (
      !stems.some((s) =>
        existsSync(path.join(path.dirname(entryFile), `${s}.vm.ts`)),
      )
    )
      problems.push(`${entry.key}: missing ${entry.dir}/${entry.file}.vm.ts`);
    if (entry.component) {
      if (!hasExport(readFileSync(entryFile, "utf8"), entry.component))
        problems.push(
          `${entry.key}: ${entry.dir}/${entry.file}.tsx does not export ${entry.component}`,
        );
    }
    const walked = walkScreen(entryFile, repoRoot);
    problems.push(...walked.problems);
    for (const file of walked.files) {
      const rel = path.relative(repoRoot, file).split(path.sep).join("/");
      const source = readFileSync(file, "utf8");
      if (source.includes(String.fromCodePoint(0x2014)))
        problems.push(`${rel}: no em-dash`);
      // A Phase 6 screen may import the shared parts of its area (../AgentFrame.tsx), never the harness, a data hook or
      // anything outside desktop/src/ss: the import must resolve to a file in that tree.
      const allowImport = (spec) => {
        const target = resolveLocal(file, spec);
        if (!target) return false;
        const inside = path.relative(path.join(repoRoot, SS_ROOT), target);
        if (inside.startsWith("..") || path.isAbsolute(inside)) return false;
        return (
          !TEST_FILE.test(target) &&
          !inside
            .split(path.sep)
            .some((part) => part === "harness" || part === "data")
        );
      };
      for (const v of scanScreenSource(path.basename(file), source, {
        allowImport,
      }))
        problems.push(`${rel}:${v.line} ${v.rule}: ${v.message}`);
    }
  }
  return [...new Set(problems)];
}
