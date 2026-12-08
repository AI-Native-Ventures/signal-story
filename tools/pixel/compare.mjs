// Pixel compare: a board crop against an app screenshot.
// Pass at 0.5% or fewer differing pixels (pixelmatch threshold 0.1, AA counted as same).
import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import pixelmatch from "pixelmatch";
import { PNG } from "pngjs";

const DEFAULT_MAX_RATIO = 0.005;

/**
 * Compare two PNG buffers.
 * @param {Buffer} refPng
 * @param {Buffer} actualPng
 * @param {{ maxRatio?: number, diffOut?: string }} [opts]
 * @returns {{ width: number, height: number, diffPixels: number, ratio: number, pass: boolean, reason?: "size" | "pixels" }}
 */
export function comparePng(refPng, actualPng, opts = {}) {
  const { maxRatio = DEFAULT_MAX_RATIO, diffOut } = opts;
  const ref = PNG.sync.read(refPng);
  const actual = PNG.sync.read(actualPng);
  const { width, height } = ref;

  if (ref.width !== actual.width || ref.height !== actual.height) {
    return { width, height, diffPixels: width * height, ratio: 1, pass: false, reason: "size" };
  }

  const diff = new PNG({ width, height });
  const diffPixels = pixelmatch(ref.data, actual.data, diff.data, width, height, {
    threshold: 0.1,
    includeAA: false,
  });
  if (diffOut) writeFileSync(diffOut, PNG.sync.write(diff));

  const ratio = diffPixels / (width * height);
  const pass = ratio <= maxRatio;
  return pass
    ? { width, height, diffPixels, ratio, pass }
    : { width, height, diffPixels, ratio, pass, reason: "pixels" };
}

function main(argv) {
  const files = [];
  let diffOut;
  let maxRatio;
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--diff") diffOut = argv[++i];
    else if (argv[i] === "--max-ratio") maxRatio = Number(argv[++i]);
    else files.push(argv[i]);
  }
  if (files.length !== 2) {
    console.error("usage: node compare.mjs ref.png app.png [--diff out.png] [--max-ratio 0.005]");
    return 2;
  }
  const result = comparePng(readFileSync(files[0]), readFileSync(files[1]), { diffOut, maxRatio });
  console.log(JSON.stringify(result));
  return result.pass ? 0 : 1;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exitCode = main(process.argv.slice(2));
}
