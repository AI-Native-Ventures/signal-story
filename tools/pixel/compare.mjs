// Pixel compare: a board crop against an app screenshot.
// Pass at 0.5% or fewer differing pixels (pixelmatch threshold 0.1, AA counted as same).
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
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
 * @returns {{ width: number, height: number, diffPixels: number, ratio: number, pass: boolean, reason?: "size" | "pixels", refSize?: { width: number, height: number }, actualSize?: { width: number, height: number } }}
 *   On a size mismatch width and height are the ref's, and refSize and actualSize carry both sizes.
 */
export function comparePng(refPng, actualPng, opts = {}) {
  const { maxRatio = DEFAULT_MAX_RATIO, diffOut } = opts;
  const ref = PNG.sync.read(refPng);
  const actual = PNG.sync.read(actualPng);
  const { width, height } = ref;

  if (ref.width !== actual.width || ref.height !== actual.height) {
    return {
      width,
      height,
      diffPixels: width * height,
      ratio: 1,
      pass: false,
      reason: "size",
      refSize: { width: ref.width, height: ref.height },
      actualSize: { width: actual.width, height: actual.height },
    };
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

/**
 * The failure message for a comparison, and the evidence a size failure needs. A pixel failure already leaves a diff
 * image; a size failure has none (the sizes differ, so there is nothing to diff), so this saves both crops
 * as `<id>.ref.png` and `<id>.actual.png` in `dir` and names both sizes in the message.
 * @param {ReturnType<typeof comparePng>} result
 * @param {Buffer} refPng
 * @param {Buffer} actualPng
 * @param {{ dir: string, id: string }} where
 * @returns {string}
 */
export function describeComparison(result, refPng, actualPng, { dir, id }) {
  if (result.reason !== "size") return JSON.stringify(result);
  mkdirSync(dir, { recursive: true });
  const refOut = path.join(dir, `${id}.ref.png`);
  const actualOut = path.join(dir, `${id}.actual.png`);
  writeFileSync(refOut, refPng);
  writeFileSync(actualOut, actualPng);
  const { refSize, actualSize } = result;
  return `reason size: ref ${refSize?.width}x${refSize?.height}, actual ${actualSize?.width}x${actualSize?.height} (crops saved: ${refOut}, ${actualOut})`;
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
