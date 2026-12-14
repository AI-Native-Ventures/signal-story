// P2-T33: no Signal Story screen reaches the old logo code. `features/discovery/businessLogo.ts` builds an
// `img.logo.dev` address with a publishable token in it; a Signal Story screen gets a logo only from the relay's
// proxy (`GET /api/ss/logo?domain=`), which keeps the token on the server. This walks the import graph from every
// file under `desktop/src/ss` (relative imports and the `@/` alias) and fails when it reaches that code.
import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const src = path.resolve(here, "..");
const FORBIDDEN = [
  "features/discovery/businessLogo.ts",
  "features/discovery/BusinessLogoMark.tsx",
];
const EXTENSIONS = [
  "",
  ".ts",
  ".tsx",
  ".mjs",
  ".js",
  "/index.ts",
  "/index.tsx",
];

function filesUnder(dir) {
  return readdirSync(dir).flatMap((name) => {
    const full = path.join(dir, name);
    if (statSync(full).isDirectory()) return filesUnder(full);
    return /\.(ts|tsx|mjs)$/.test(name) ? [full] : [];
  });
}

/** The module specifiers a file imports or re-exports (static and dynamic). */
export function specifiersOf(text) {
  const found = [];
  const pattern =
    /(?:import|export)\s[^"';]*?from\s*["']([^"']+)["']|import\s*["']([^"']+)["']|import\(\s*["']([^"']+)["']\s*\)/g;
  for (const match of text.matchAll(pattern)) {
    found.push(match[1] ?? match[2] ?? match[3]);
  }
  return found;
}

function resolve(from, specifier) {
  let base;
  if (specifier.startsWith("."))
    base = path.resolve(path.dirname(from), specifier);
  else if (specifier.startsWith("@/"))
    base = path.join(src, specifier.slice(2));
  else return null;
  for (const extension of EXTENSIONS) {
    const candidate = base + extension;
    if (existsSync(candidate) && statSync(candidate).isFile()) return candidate;
  }
  return null;
}

/** Every file reachable from `roots`, with the file that first reached it. */
export function reachable(roots) {
  const via = new Map();
  const queue = [...roots];
  for (const root of roots) via.set(root, null);
  while (queue.length > 0) {
    const file = queue.shift();
    for (const specifier of specifiersOf(readFileSync(file, "utf8"))) {
      const target = resolve(file, specifier);
      if (target !== null && !via.has(target)) {
        via.set(target, file);
        queue.push(target);
      }
    }
  }
  return via;
}

test("the import walker sees relative imports, re-exports, dynamic imports and the @/ alias", () => {
  const text = [
    'import { a } from "./a.ts";',
    'export { b } from "../b.ts";',
    'import "./side.ts";',
    'const c = await import("./c.ts");',
    'import x from "@/shared/x";',
    'import { t } from "@signal-story/i18n";',
  ].join("\n");
  assert.deepEqual(specifiersOf(text), [
    "./a.ts",
    "../b.ts",
    "./side.ts",
    "./c.ts",
    "@/shared/x",
    "@signal-story/i18n",
  ]);
});

test("no file under desktop/src/ss reaches the old logo code that carries a Logo.dev token", () => {
  const roots = filesUnder(path.join(src, "ss")).filter(
    (file) => !/\.test\.mjs$/.test(file),
  );
  assert.ok(roots.length > 50, "the walk found the Signal Story files");
  const seen = reachable(roots);
  for (const forbidden of FORBIDDEN) {
    const full = path.join(src, forbidden);
    assert.ok(
      existsSync(full),
      `${forbidden} still exists, so this guard is not vacuous`,
    );
    const chain = [];
    for (let file = seen.has(full) ? full : null; file; file = seen.get(file)) {
      chain.push(path.relative(src, file));
    }
    assert.deepEqual(
      chain,
      [],
      `reached ${forbidden} through ${chain.join(" <- ")}`,
    );
  }
});

test("the walker does reach a file it should (so a pass above is not an empty walk)", () => {
  const roots = filesUnder(path.join(src, "ss")).filter(
    (file) => !/\.test\.mjs$/.test(file),
  );
  const seen = reachable(roots);
  assert.ok(
    [...seen.keys()].some((file) =>
      file.endsWith(path.join("shared", "api", "tauriTransport.ts")),
    ),
    "the @/ alias import of tauriTransport is followed",
  );
});
