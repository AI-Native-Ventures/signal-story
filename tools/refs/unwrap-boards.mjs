// Unwrap design boards (*.dc.html) into static, self-contained HTML.
//
// A board file is an <x-dc> wrapper: a <helmet> (Google Fonts <link> plus a <style>), the board's
// own markup, and a trailing <script> that only the canvas runtime needs. The output keeps the
// board's markup and styles, drops every script and external link, points @font-face at the
// stored woff2 files and rewrites /_blob/<id> through blob-map.json. Asset paths are relative to
// the written file, so the output opens from disk with no server.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const FONTS_DIR = path.join(repoRoot, "packages/ui/assets/fonts");
const BLOB_MAP = path.join(repoRoot, "tools/refs/blob-map.json");

/** Boards that mimic another product (WhatsApp) or document the journey: kept as reference only. */
const REFERENCE_ONLY = ["client/Main", "client/Notice", "entrepreneur/Utility", "journey/*"];

/** One @font-face per stored file: DM Sans at the weights the boards load, Poppins 600. */
const FONT_FACES = [
  { family: "DM Sans", weight: 400, file: "dm-sans-latin-400-normal.woff2" },
  { family: "DM Sans", weight: 500, file: "dm-sans-latin-500-normal.woff2" },
  { family: "DM Sans", weight: 600, file: "dm-sans-latin-600-normal.woff2" },
  { family: "DM Sans", weight: 700, file: "dm-sans-latin-700-normal.woff2" },
  { family: "Poppins", weight: 600, file: "poppins-latin-600-normal.woff2" },
];

export function isReferenceOnly(name) {
  return REFERENCE_ONLY.some((pattern) =>
    pattern.endsWith("/*") ? name.startsWith(pattern.slice(0, -1)) : name === pattern,
  );
}

const sha256 = (data) => createHash("sha256").update(data).digest("hex");
const toPosix = (p) => p.split(path.sep).join("/");

function relativeUrl(fromDir, target) {
  const rel = encodeURI(toPosix(path.relative(fromDir, target)));
  return rel.startsWith(".") ? rel : `./${rel}`;
}

function fontFaceCss(fromDir) {
  return FONT_FACES.map(
    ({ family, weight, file }) =>
      `@font-face{font-family:"${family}";font-style:normal;font-weight:${weight};font-display:block;` +
      `src:url(${relativeUrl(fromDir, path.join(FONTS_DIR, file))}) format("woff2")}`,
  ).join("\n");
}

/** Pull the <helmet> styles and the board markup out of an <x-dc> wrapper. */
function parseBoard(source, name) {
  const wrapper = /<x-dc>([\s\S]*)<\/x-dc>/.exec(source);
  if (!wrapper) throw new Error(`${name}: no <x-dc> wrapper`);
  const helmet = /<helmet>([\s\S]*?)<\/helmet>/.exec(wrapper[1]);
  if (!helmet) throw new Error(`${name}: no <helmet>`);
  const markup = wrapper[1].replace(helmet[0], "").trim();

  const styles = [];
  const leftover = helmet[1]
    .replace(/<link\b[^>]*>/gi, "") // the Google Fonts stylesheet; fonts are self-hosted
    .replace(/<style\b[^>]*>([\s\S]*?)<\/style>/gi, (_, css) => {
      styles.push(css.trim());
      return "";
    })
    .trim();
  if (leftover) throw new Error(`${name}: unexpected helmet content: ${leftover.slice(0, 60)}`);

  const title = /<title>([\s\S]*?)<\/title>/i.exec(source)?.[1].trim() ?? name;
  return { title, styles, markup };
}

function boardSize(entry, name) {
  if (!entry || !Number.isFinite(entry.w) || !Number.isFinite(entry.h)) {
    throw new Error(`${name}: canvas.json has no w and h`);
  }
  return { width: entry.w, height: entry.h };
}

function buildHtml({ title, styles, markup, width, height, outDir, blobMap, name }) {
  const html = [
    "<!doctype html>",
    '<html lang="en">',
    "<head>",
    '<meta charset="utf-8">',
    `<meta name="board-size" content="${width}x${height}">`,
    `<title>${title}</title>`,
    `<style>\n${fontFaceCss(outDir)}\n</style>`,
    ...styles.map((css) => `<style>\n${css}\n</style>`),
    "</head>",
    "<body>",
    markup,
    "</body>",
    "</html>",
    "",
  ]
    .join("\n")
    .replace(/\/_blob\/([0-9a-f]{32})/g, (_, id) => {
      // An entry is a path, or an object { path, source } when the image's origin is recorded.
      const entry = blobMap[id];
      const stored = typeof entry === "string" ? entry : entry?.path;
      if (!stored) throw new Error(`${name}: unknown blob ${id} (not in tools/refs/blob-map.json)`);
      return relativeUrl(outDir, path.join(repoRoot, stored));
    });

  if (/<script\b/i.test(html)) throw new Error(`${name}: script in output`);
  if (html.includes("/_blob/")) throw new Error(`${name}: unrewritten blob url`);
  const external = html.match(/https?:\/\/(?!www\.w3\.org\/)[^\s"'()<>]+/);
  if (external) throw new Error(`${name}: external url in output: ${external[0]}`);
  return html;
}

/**
 * Unwrap every board listed in `<canvases>/<surface>/canvas.json` into `<out>/html/<surface>/<Board>.html`
 * and write `<out>/manifest.json`. `only` limits the run to names like "admin/SignIn"; the manifest then
 * keeps its other entries and replaces just those boards.
 * @param {{ canvases: string, out: string, only?: string[] }} args
 * @returns {Promise<{ boards: { surface: string, board: string, width: number, height: number, htmlSha256: string, referenceOnly: boolean }[] }>}
 */
export async function unwrapBoards({ canvases, out, only }) {
  const blobMap = JSON.parse(readFileSync(BLOB_MAP, "utf8"));
  const surfaces = readdirSync(canvases, { withFileTypes: true })
    .filter((d) => d.isDirectory())
    .map((d) => d.name)
    .sort();

  const boards = [];
  const seen = new Set();
  for (const surface of surfaces) {
    let canvas;
    try {
      canvas = JSON.parse(readFileSync(path.join(canvases, surface, "canvas.json"), "utf8"));
    } catch (err) {
      if (err.code === "ENOENT") continue; // not a surface folder
      throw err;
    }
    const names = Object.keys(canvas.boards ?? {}).sort();
    for (const file of names) {
      const board = file.replace(/\.dc\.html$/, "");
      const name = `${surface}/${board}`;
      if (only && !only.includes(name)) continue;
      seen.add(name);

      const { width, height } = boardSize(canvas.boards[file], name);
      const outDir = path.join(out, "html", surface);
      const parsed = parseBoard(readFileSync(path.join(canvases, surface, file), "utf8"), name);
      const html = buildHtml({ ...parsed, width, height, outDir, blobMap, name });

      mkdirSync(outDir, { recursive: true });
      writeFileSync(path.join(outDir, `${board}.html`), html);
      boards.push({ surface, board, width, height, htmlSha256: sha256(html), referenceOnly: isReferenceOnly(name) });
    }
  }
  const missing = (only ?? []).filter((n) => !seen.has(n));
  if (missing.length) throw new Error(`board not found: ${missing.join(", ")}`);

  // A partial run replaces just its own entries: the other boards' html stays on disk, so their
  // manifest entries must stay too. Order is always by surface, then board.
  const manifestPath = path.join(out, "manifest.json");
  const kept = only && existsSync(manifestPath) ? JSON.parse(readFileSync(manifestPath, "utf8")).boards : [];
  const merged = new Map(kept.map((b) => [`${b.surface}/${b.board}`, b]));
  for (const b of boards) merged.set(`${b.surface}/${b.board}`, b);
  const compare = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
  const manifest = {
    boards: [...merged.values()].sort((a, b) => compare(a.surface, b.surface) || compare(a.board, b.board)),
  };

  mkdirSync(out, { recursive: true });
  writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`);
  return manifest;
}

function parseArgs(argv) {
  const args = {};
  for (let i = 0; i < argv.length; i += 2) {
    const key = argv[i];
    if (!key.startsWith("--") || argv[i + 1] === undefined) throw new Error(`bad argument: ${key}`);
    args[key.slice(2)] = argv[i + 1];
  }
  return args;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = parseArgs(process.argv.slice(2));
  if (!args.canvases || !args.out) {
    console.error("usage: node tools/refs/unwrap-boards.mjs --canvases <dir> --out <dir> [--only a/B,c/D]");
    process.exit(2);
  }
  unwrapBoards({
    canvases: path.resolve(args.canvases),
    out: path.resolve(args.out),
    only: args.only?.split(","),
  }).then(
    (m) => console.log(`unwrapped ${m.boards.length} boards into ${args.out}`),
    (err) => {
      console.error(err.message);
      process.exit(1);
    },
  );
}
