// Fail when ui-refs/html changed without ui-refs/manifest.json.
//
// Every manifest entry must have a board html file with the stored sha256, and every board html
// file must have a manifest entry. Plain node: no dependencies, so CI runs it without pnpm.
import { createHash } from "node:crypto";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");

/**
 * @param {{ manifest?: string, html?: string }} args
 *   manifest defaults to ui-refs/manifest.json at the repo root; html defaults to the `html`
 *   folder beside the manifest.
 * @returns {string[]} names ("surface/Board") that are out of date, empty when the refs are current.
 */
export function checkManifest({ manifest = path.join(repoRoot, "ui-refs/manifest.json"), html } = {}) {
  const htmlDir = html ?? path.join(path.dirname(manifest), "html");
  if (!existsSync(manifest)) {
    // Board html with no manifest must fail, not pass for lack of anything to compare.
    if (listHtml(htmlDir).length > 0) return ["manifest missing"];
    throw new Error(`manifest not found: ${manifest}`);
  }
  const { boards } = JSON.parse(readFileSync(manifest, "utf8"));

  const stale = [];
  const listed = new Set();
  for (const { surface, board, htmlSha256 } of boards) {
    const name = `${surface}/${board}`;
    listed.add(name);
    const file = path.join(htmlDir, surface, `${board}.html`);
    const actual = existsSync(file) ? createHash("sha256").update(readFileSync(file)).digest("hex") : null;
    if (actual !== htmlSha256) stale.push(name);
  }
  for (const name of listHtml(htmlDir)) if (!listed.has(name)) stale.push(name);
  return stale;
}

/** Names ("surface/Board") of every board html file under `htmlDir`. */
function listHtml(htmlDir) {
  if (!existsSync(htmlDir)) return [];
  const names = [];
  for (const dirent of readdirSync(htmlDir, { withFileTypes: true })) {
    if (!dirent.isDirectory()) continue;
    for (const file of readdirSync(path.join(htmlDir, dirent.name))) {
      if (file.endsWith(".html")) names.push(`${dirent.name}/${file.slice(0, -5)}`);
    }
  }
  return names;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const flag = process.argv.indexOf("--manifest");
  const manifest = flag > -1 ? path.resolve(process.argv[flag + 1]) : undefined;
  const stale = checkManifest({ manifest });
  for (const name of stale) console.error(`refs out of date: ${name}`);
  process.exit(stale.length > 0 ? 1 : 0);
}
