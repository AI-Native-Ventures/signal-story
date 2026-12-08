// Builds the data the Phase 0 proof page reads, from a capture run.
//
//   SS_PROOF_DIR=<raw> pnpm -C packages/ui test:visual --workers=3        capture (clears <raw> first)
//   node tools/proof/build-proof-data.mjs --in <raw> --out <out>           build
//
// Output (all under --out):
//   summary.json            counts per family, worst 10, interactive test results, file lists
//   data/<family>.json      array of { id, family, board, nth, ratio, ink, pass, w, h, img } (more files: <family>-2.json ...)
//                           img is one WebP data URI: board crop | gallery render | diff, left to right, 8px white gutters
//   shots/<family>-390.webp, shots/<family>-1440.webp, shots/index.json
//                           full-page gallery screenshots of one family (light theme). A page taller than one WebP
//                           allows is cut at a row of stories: <family>-390.webp, <family>-390-2.webp, ...
//
// Options: --gallery-url <url> (use a running gallery; default: start Vite on SS_GALLERY_PORT, default 4173),
//          --skip-shots, --max-file-mb <n> (default 12).
// Needs Chromium from Playwright (the one the visual run uses). No other dependency.
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, readdirSync, realpathSync, rmSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

const GUTTER = 8;
const MAX_FILES = 120;
/** WebP cannot encode more than 16383 px on a side; leave room. */
const MAX_SHOT_HEIGHT = 12000;
const SHOT_WIDTHS = [390, 1440];
const here = path.dirname(fileURLToPath(import.meta.url));
const uiDir = path.resolve(here, "..", "..", "packages", "ui");

/** @param {string} file @returns {any[]} */
export function readJsonl(file) {
  if (!existsSync(file)) return [];
  return readFileSync(file, "utf8")
    .split("\n")
    .filter((l) => l.trim())
    .map((l) => JSON.parse(l));
}

/** The test group a spec file belongs to: `lists-content.spec.ts` is `lists`, `controls.spec.ts` is `controls`. */
export function testGroup(file) {
  return path
    .basename(file)
    .replace(/\.spec\.[cm]?[jt]s$/, "")
    .replace(/-content$/, "");
}

const isVisualFile = (file) => path.basename(file) === "visual.spec.ts";
const emptyTests = () => ({ passed: 0, failed: 0, skipped: 0, total: 0 });

function tally(t, status) {
  t.total++;
  if (status === "passed") t.passed++;
  else if (status === "skipped") t.skipped++;
  else t.failed++;
}

/**
 * Pure: the numbers for summary.json and the per-item `pass`.
 * @param {{ results: any[], tests: any[], stories: any[] }} input
 */
export function summarize({ results, tests, stories }) {
  // The last line per id wins (a rerun into the same dir).
  const byId = new Map();
  for (const r of results) byId.set(r.id, r);

  const visualStatus = new Map();
  const interactiveByGroup = new Map();
  const visualTotals = emptyTests();
  const interactiveTotals = emptyTests();
  for (const t of tests) {
    if (isVisualFile(t.file)) {
      tally(visualTotals, t.status);
      const id = /^matches board: (.+)$/.exec(t.title)?.[1];
      if (id) visualStatus.set(id, t.status);
    } else {
      const g = testGroup(t.file);
      if (!interactiveByGroup.has(g)) interactiveByGroup.set(g, emptyTests());
      tally(interactiveByGroup.get(g), t.status);
      tally(interactiveTotals, t.status);
    }
  }

  /** A comparison passes when its pixels and ink pass and, if the visual test was recorded, that test passed. */
  const passes = (r) => r.pass && (visualStatus.get(r.id) ?? "passed") === "passed";

  const families = new Map();
  const fam = (name) => {
    if (!families.has(name)) {
      families.set(name, { stories: 0, withRef: 0, captured: 0, passing: 0, failing: 0, maxRatio: 0, interactive: emptyTests() });
    }
    return families.get(name);
  };
  for (const s of stories) {
    const f = fam(s.family);
    f.stories++;
    if (s.hasRef) f.withRef++;
  }
  for (const r of byId.values()) {
    const f = fam(r.family);
    f.captured++;
    if (passes(r)) f.passing++;
    else f.failing++;
    f.maxRatio = Math.max(f.maxRatio, r.ratio);
  }
  for (const [g, t] of interactiveByGroup) fam(g).interactive = t;

  const worst10 = [...byId.values()]
    .sort((a, b) => b.ratio - a.ratio || a.id.localeCompare(b.id))
    .slice(0, 10)
    .map((r) => ({ id: r.id, family: r.family, ratio: r.ratio, ink: r.ink, pass: passes(r), ...(r.reason ? { reason: r.reason } : {}) }));

  const all = [...byId.values()];
  const totals = {
    stories: stories.length,
    withRef: stories.filter((s) => s.hasRef).length,
    captured: all.length,
    passing: all.filter(passes).length,
    failing: all.filter((r) => !passes(r)).length,
    maxRatio: all.reduce((m, r) => Math.max(m, r.ratio), 0),
    visualTests: visualTotals,
    interactiveTests: interactiveTotals,
  };
  return { totals, families: Object.fromEntries([...families].sort(([a], [b]) => a.localeCompare(b))), worst10, passes, byId };
}

/**
 * Pure: cuts items into chunks whose JSON stays under `maxBytes`. An item bigger than the limit gets a chunk of its own.
 * @template T
 * @param {T[]} items
 * @param {number} maxBytes
 * @param {(item: T) => number} size
 * @returns {T[][]}
 */
export function splitBySize(items, maxBytes, size) {
  const chunks = [];
  let cur = [];
  let bytes = 2;
  for (const item of items) {
    const n = size(item) + 1;
    if (cur.length > 0 && bytes + n > maxBytes) {
      chunks.push(cur);
      cur = [];
      bytes = 2;
    }
    cur.push(item);
    bytes += n;
  }
  if (cur.length > 0) chunks.push(cur);
  return chunks;
}

/** Pure: where to cut a tall page. `rowTops` are the sorted tops of the story rows; returns [y0, y1) pairs. */
export function planSlices(totalHeight, rowTops, maxHeight = MAX_SHOT_HEIGHT) {
  const slices = [];
  let y0 = 0;
  while (totalHeight - y0 > maxHeight) {
    const cut = [...rowTops].filter((t) => t > y0 && t - y0 <= maxHeight).pop() ?? y0 + maxHeight;
    slices.push([y0, cut]);
    y0 = cut;
  }
  slices.push([y0, totalHeight]);
  return slices;
}

/** Runs in the browser: `compose(ref, actual, diff)` draws the three PNGs (base64) side by side and returns a WebP data URI. */
const browserHelpers = `
  window.loadImg = (b64) => new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error("image did not decode"));
    img.src = "data:image/png;base64," + b64;
  });
  window.compose = async (refB64, actualB64, diffB64, gutter) => {
    const ref = await window.loadImg(refB64);
    const actual = await window.loadImg(actualB64);
    const diff = diffB64 ? await window.loadImg(diffB64) : null;
    const diffW = diff ? diff.width : Math.max(ref.width, actual.width);
    const diffH = diff ? diff.height : Math.max(ref.height, actual.height);
    const w = ref.width + actual.width + diffW + gutter * 2;
    const h = Math.max(ref.height, actual.height, diffH);
    const c = document.createElement("canvas");
    c.width = w;
    c.height = h;
    const g = c.getContext("2d");
    g.fillStyle = "#fff";
    g.fillRect(0, 0, w, h);
    g.drawImage(ref, 0, 0);
    g.drawImage(actual, ref.width + gutter, 0);
    const dx = ref.width + actual.width + gutter * 2;
    if (diff) g.drawImage(diff, dx, 0);
    else {
      g.fillStyle = "#e9e9ee";
      g.fillRect(dx, 0, diffW, diffH);
      g.fillStyle = "#b3261e";
      g.font = "14px sans-serif";
      g.fillText("size mismatch: no diff", dx + 8, 20);
      g.fillText("ref " + ref.width + "x" + ref.height + ", render " + actual.width + "x" + actual.height, dx + 8, 40);
    }
    return c.toDataURL("image/webp", 0.9);
  };
  window.toWebp = async (b64, quality) => {
    const img = await window.loadImg(b64);
    const c = document.createElement("canvas");
    c.width = img.width;
    c.height = img.height;
    c.getContext("2d").drawImage(img, 0, 0);
    return c.toDataURL("image/webp", quality).split(",")[1];
  };
`;

/** The command line as options. Throws a usage message for an unknown flag or a missing --in/--out. */
export function parseArgs(argv) {
  const opts = { maxFileMb: 12, skipShots: false };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--in") opts.in = argv[++i];
    else if (a === "--out") opts.out = argv[++i];
    else if (a === "--gallery-url") opts.galleryUrl = argv[++i];
    else if (a === "--max-file-mb") opts.maxFileMb = Number(argv[++i]);
    else if (a === "--skip-shots") opts.skipShots = true;
    else throw new Error(`unknown argument ${a}`);
  }
  if (!opts.in || !opts.out) throw new Error("usage: build-proof-data.mjs --in <proof dir> --out <output dir> [--gallery-url url] [--skip-shots] [--max-file-mb 12]");
  return opts;
}

async function startGallery(url) {
  const port = Number(process.env.SS_GALLERY_PORT ?? 4173);
  const origin = url ?? `http://127.0.0.1:${port}`;
  const up = async () => {
    try {
      return (await fetch(origin)).ok;
    } catch {
      return false;
    }
  };
  if (await up()) return { origin, stop: () => {} };
  if (url) throw new Error(`no gallery answers at ${url}`);
  const vite = path.join(uiDir, "node_modules", "vite", "bin", "vite.js");
  const child = spawn(process.execPath, [vite, "--config", "vite.config.ts", "--port", String(port), "--strictPort"], {
    cwd: uiDir,
    env: { ...process.env, SS_GALLERY_PORT: String(port) },
    stdio: ["ignore", "ignore", "inherit"],
  });
  for (let i = 0; i < 240; i++) {
    if (await up()) return { origin, stop: () => child.kill() };
    await new Promise((r) => setTimeout(r, 250));
  }
  child.kill();
  throw new Error("the gallery did not start within 60 s");
}

async function buildComposites({ page, items, inDir }) {
  const out = [];
  for (const r of items) {
    const b64 = (name) => readFileSync(path.join(inDir, `${r.id}.${name}.png`)).toString("base64");
    const diffFile = path.join(inDir, `${r.id}.diff.png`);
    const img = await page.evaluate(
      ([ref, actual, diff, gutter]) => window.compose(ref, actual, diff, gutter),
      [b64("ref"), b64("actual"), existsSync(diffFile) ? readFileSync(diffFile).toString("base64") : null, GUTTER],
    );
    out.push(img);
  }
  return out;
}

async function screenshotFamily({ browser, helper, origin, family, width, outDir }) {
  const ctx = await browser.newContext({ viewport: { width, height: 900 }, deviceScaleFactor: 1, colorScheme: "light", serviceWorkers: "block" });
  const page = await ctx.newPage();
  try {
    await page.goto(`${origin}/#family=${family}`);
    await page.locator("[data-family]").waitFor();
    await page.evaluate(() => document.fonts.ready);
    await page.evaluate(() => Promise.all([...document.images].map((img) => img.decode().catch(() => undefined))));
    await page.waitForTimeout(300);
    const { total, rowTops, stories } = await page.evaluate(() => {
      const tops = new Set([...document.querySelectorAll("[data-family-story]")].map((el) => Math.round(el.getBoundingClientRect().top + window.scrollY)));
      return { total: document.documentElement.scrollHeight, rowTops: [...tops].sort((a, b) => a - b), stories: tops.size === 0 ? 0 : document.querySelectorAll("[data-family-story]").length };
    });
    // A story with a row to itself must not be cut: cut a few px above the row's caption.
    const slices = planSlices(total, rowTops.map((t) => t - 4));
    const files = [];
    for (const [i, [y0, y1]] of slices.entries()) {
      const png = await page.screenshot({ fullPage: true, clip: { x: 0, y: y0, width, height: y1 - y0 }, type: "png" });
      const webp = await helper.evaluate((b64) => window.toWebp(b64, 0.85), png.toString("base64"));
      const name = `${family}-${width}${i === 0 ? "" : `-${i + 1}`}.webp`;
      const buf = Buffer.from(webp, "base64");
      writeFileSync(path.join(outDir, name), buf);
      files.push({ family, viewport: width, part: i + 1, file: `shots/${name}`, width, height: y1 - y0, bytes: buf.length, stories });
    }
    return files;
  } finally {
    await ctx.close();
  }
}

export async function build(opts) {
  const inDir = path.resolve(opts.in);
  const outDir = path.resolve(opts.out);
  const maxBytes = opts.maxFileMb * 1024 * 1024;
  const results = readJsonl(path.join(inDir, "results.jsonl"));
  const tests = readJsonl(path.join(inDir, "tests.jsonl"));
  const storiesFile = path.join(inDir, "stories.json");
  if (results.length === 0) throw new Error(`no comparisons in ${inDir}/results.jsonl: run the capture first`);
  const stories = existsSync(storiesFile) ? JSON.parse(readFileSync(storiesFile, "utf8")) : [];
  const sum = summarize({ results, tests, stories });

  // Start from an empty output dir (only the folders this tool owns).
  mkdirSync(outDir, { recursive: true });
  for (const sub of ["data", "shots"]) rmSync(path.join(outDir, sub), { recursive: true, force: true });
  rmSync(path.join(outDir, "summary.json"), { force: true });
  mkdirSync(path.join(outDir, "data"));
  mkdirSync(path.join(outDir, "shots"));

  const browser = await chromium.launch();
  let gallery;
  try {
    const helper = await (await browser.newContext()).newPage();
    await helper.addScriptTag({ content: browserHelpers });

    // 1. Composites, one data file (or more) per family.
    const byFamily = new Map();
    for (const r of sum.byId.values()) {
      if (!byFamily.has(r.family)) byFamily.set(r.family, []);
      byFamily.get(r.family).push(r);
    }
    const dataFiles = {};
    for (const [family, rows] of [...byFamily].sort(([a], [b]) => a.localeCompare(b))) {
      rows.sort((a, b) => a.id.localeCompare(b.id));
      const imgs = await buildComposites({ page: helper, items: rows, inDir });
      const items = rows.map((r, i) => ({
        id: r.id,
        family: r.family,
        board: r.board,
        nth: r.nth,
        ratio: r.ratio,
        ink: r.ink,
        pass: sum.passes(r),
        w: r.width,
        h: r.height,
        img: imgs[i],
      }));
      const chunks = splitBySize(items, maxBytes, (it) => Buffer.byteLength(JSON.stringify(it)));
      dataFiles[family] = [];
      for (const [i, chunk] of chunks.entries()) {
        const name = `data/${family}${i === 0 ? "" : `-${i + 1}`}.json`;
        writeFileSync(path.join(outDir, name), JSON.stringify(chunk));
        dataFiles[family].push(name);
      }
      console.log(`data ${family}: ${rows.length} items, ${chunks.length} file(s)`);
    }

    // 2. Gallery screenshots, one page per family.
    const shots = [];
    if (!opts.skipShots) {
      gallery = await startGallery(opts.galleryUrl);
      const families = [...new Set([...stories.map((s) => s.family), ...byFamily.keys()])].sort();
      for (const family of families) {
        for (const width of SHOT_WIDTHS) {
          shots.push(...(await screenshotFamily({ browser, helper, origin: gallery.origin, family, width, outDir: path.join(outDir, "shots") })));
        }
        console.log(`shots ${family}: done`);
      }
    }
    writeFileSync(path.join(outDir, "shots", "index.json"), JSON.stringify(shots, null, 1));

    // 3. summary.json
    for (const [family, f] of Object.entries(sum.families)) {
      f.dataFiles = dataFiles[family] ?? [];
      f.shots = shots.filter((s) => s.family === family).map((s) => s.file);
    }
    const summary = { generatedAt: new Date().toISOString(), totals: sum.totals, families: sum.families, worst10: sum.worst10 };
    writeFileSync(path.join(outDir, "summary.json"), JSON.stringify(summary, null, 1));
  } finally {
    await browser.close();
    gallery?.stop();
  }

  const listing = listFiles(outDir);
  if (listing.length >= MAX_FILES) throw new Error(`${listing.length} output files, the limit is ${MAX_FILES - 1}`);
  const tooBig = listing.filter((f) => f.file.startsWith("data/") && f.bytes > maxBytes);
  if (tooBig.length) console.warn(`over ${opts.maxFileMb} MB (a single item is larger than the limit): ${tooBig.map((f) => f.file).join(", ")}`);
  console.log(`${listing.length} files, ${(listing.reduce((n, f) => n + f.bytes, 0) / 1048576).toFixed(1)} MB in ${outDir}`);
  return listing;
}

function listFiles(dir, base = dir) {
  const rows = [];
  for (const name of readdirSync(dir).sort()) {
    const full = path.join(dir, name);
    if (statSync(full).isDirectory()) rows.push(...listFiles(full, base));
    else rows.push({ file: path.relative(base, full), bytes: statSync(full).size });
  }
  return rows;
}

if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  build(parseArgs(process.argv.slice(2))).catch((e) => {
    console.error(e.message);
    process.exitCode = 1;
  });
}
