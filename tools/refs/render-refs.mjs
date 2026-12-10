// Render static boards (ui-refs/html/<surface>/<Board>.html) to reference PNGs.
//
// Every render uses the stored fonts and images only: any request that is not a file: URL is
// blocked and reported in `externalRequests`. A render fails (never silently draws a fallback
// font) when DM Sans is not loaded, or when a local image or font file does not load.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { chromium } from "playwright";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const NAV_TIMEOUT_MS = 30_000;
const PHONE_SURFACES = new Set(["client", "entrepreneur"]);
const PHONE_VIEWPORT = { width: 390, height: 844 };
const ADMIN_WIDTH = 1440;

function listBoards(htmlDir) {
  const boards = [];
  for (const dirent of readdirSync(htmlDir, { withFileTypes: true })) {
    if (!dirent.isDirectory()) continue;
    for (const file of readdirSync(path.join(htmlDir, dirent.name)).sort()) {
      if (file.endsWith(".html")) {
        boards.push({ surface: dirent.name, board: file.slice(0, -5), file: path.join(htmlDir, dirent.name, file) });
      }
    }
  }
  return boards.sort((a, b) => `${a.surface}/${a.board}`.localeCompare(`${b.surface}/${b.board}`));
}

function boardSize(source, name) {
  const m = /<meta name="board-size" content="(\d+)x(\d+)">/.exec(source);
  if (!m) throw new Error(`${name}: no board-size meta`);
  return { width: Number(m[1]), height: Number(m[2]) };
}

/** Block everything that is not a file: URL; serve woff2 from `fontsDir` when one is given. */
async function installRoutes(page, { fontsDir, externalRequests }) {
  await page.route("**/*", async (route) => {
    const url = route.request().url();
    if (!url.startsWith("file:")) {
      externalRequests.push(url);
      return route.abort();
    }
    if (fontsDir !== undefined && new URL(url).pathname.endsWith(".woff2")) {
      const file = path.join(fontsDir, path.basename(decodeURIComponent(new URL(url).pathname)));
      if (!existsSync(file)) return route.abort();
      return route.fulfill({ body: readFileSync(file), contentType: "font/woff2" });
    }
    return route.continue();
  });
}

async function assertFontsLoaded(page, name) {
  const state = await page.evaluate(async () => {
    await document.fonts.ready;
    const faces = [...document.fonts];
    await Promise.all(faces.map((f) => f.load().catch(() => undefined)));
    return {
      dmSansFaces: faces.filter((f) => f.family.replace(/["']/g, "") === "DM Sans").length,
      notLoaded: faces.filter((f) => f.status !== "loaded").map((f) => `${f.family} ${f.weight}`),
      checked: document.fonts.check('15px "DM Sans"'),
    };
  });
  if (state.dmSansFaces === 0 || state.notLoaded.length > 0 || !state.checked) {
    const detail = state.dmSansFaces === 0 ? "no DM Sans face declared" : state.notLoaded.join(", ") || "check failed";
    throw new Error(`font not loaded: ${detail} (${name})`);
  }
}

async function assertAssetsLoaded(page, failedFiles, name) {
  // Blocked non-file images are reported through externalRequests instead.
  const brokenImages = await page.evaluate(() =>
    [...document.images]
      .filter((img) => (img.currentSrc || img.src).startsWith("file:") && !(img.complete && img.naturalWidth > 0))
      .map((img) => img.currentSrc || img.src),
  );
  const broken = [...new Set([...brokenImages, ...failedFiles])];
  if (broken.length > 0) throw new Error(`asset not loaded: ${broken.join(", ")} (${name})`);
}

function pngSize(buf) {
  return { width: buf.readUInt32BE(16), height: buf.readUInt32BE(20) };
}

/**
 * @param {{ html?: string, out: string, only?: string[], fontsDir?: string }} args
 *   html defaults to "ui-refs/html" at the repo root. `fontsDir`, when given, replaces the stored
 *   fonts: woff2 requests are answered from that directory (a missing file fails the font check).
 * @returns {Promise<{ surface: string, board: string, width: number, height: number, pngPath: string, pngSha256: string, externalRequests: string[] }[]>}
 */
export async function renderRefs({ html = path.join(repoRoot, "ui-refs/html"), out, only, fontsDir }) {
  const htmlDir = path.resolve(html);
  const all = listBoards(htmlDir);
  const selected = only ? all.filter((b) => only.includes(`${b.surface}/${b.board}`)) : all;
  const missing = (only ?? []).filter((n) => !selected.some((b) => `${b.surface}/${b.board}` === n));
  if (missing.length) throw new Error(`board not found: ${missing.join(", ")}`);

  const results = [];
  const browser = await chromium.launch();
  try {
    for (const { surface, board, file } of selected) {
      const name = `${surface}/${board}`;
      // Portal boards are phones: 390 x 844 whatever the file says. Admin and journey keep their own size.
      const { width, height } = PHONE_SURFACES.has(surface)
        ? PHONE_VIEWPORT
        : boardSize(readFileSync(file, "utf8"), name);
      const context = await browser.newContext({
        viewport: { width, height },
        deviceScaleFactor: 1,
        serviceWorkers: "block",
      });
      try {
        const page = await context.newPage();
        const externalRequests = [];
        const failedFiles = [];
        page.on("requestfailed", (req) => {
          if (req.url().startsWith("file:")) failedFiles.push(req.url());
        });
        await installRoutes(page, { fontsDir, externalRequests });
        await page.goto(pathToFileURL(file).href, { timeout: NAV_TIMEOUT_MS });
        await assertFontsLoaded(page, name);
        await assertAssetsLoaded(page, failedFiles, name);

        // Admin boards grow with their content; phone boards are exactly the viewport. Check the width before the
        // capture: a full-page screenshot of an oversized board is slow and can fail in the browser ("Unable to
        // capture screenshot"), and the rule needs only the layout width.
        if (surface === "admin") {
          const contentWidth = await page.evaluate(() =>
            Math.max(document.documentElement.scrollWidth, document.body?.scrollWidth ?? 0),
          );
          if (Math.max(contentWidth, width) !== ADMIN_WIDTH) {
            throw new Error(`board wider than ${ADMIN_WIDTH}: ${name}`);
          }
        }
        const png = await page.screenshot({ fullPage: surface === "admin", animations: "disabled", caret: "hide" });
        if (surface === "admin" && pngSize(png).width !== ADMIN_WIDTH) {
          throw new Error(`board wider than ${ADMIN_WIDTH}: ${name}`);
        }
        const pngPath = path.join(path.resolve(out), surface, `${board}.png`);
        mkdirSync(path.dirname(pngPath), { recursive: true });
        writeFileSync(pngPath, png);
        results.push({
          surface,
          board,
          ...pngSize(png),
          pngPath,
          pngSha256: createHash("sha256").update(png).digest("hex"),
          externalRequests,
        });
      } finally {
        await context.close();
      }
    }
  } finally {
    await browser.close();
  }
  return results;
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
  if (!args.out) {
    console.error("usage: node tools/refs/render-refs.mjs --out <dir> [--html <dir>] [--only a/B,c/D]");
    process.exit(2);
  }
  renderRefs({ html: args.html, out: args.out, only: args.only?.split(",") }).then(
    (results) => {
      const external = results.filter((r) => r.externalRequests.length > 0);
      console.log(`rendered ${results.length} boards into ${args.out}`);
      for (const r of external) console.error(`external requests blocked in ${r.surface}/${r.board}: ${r.externalRequests.join(", ")}`);
      if (external.length > 0) process.exit(1);
    },
    (err) => {
      console.error(err.message);
      process.exit(1);
    },
  );
}
