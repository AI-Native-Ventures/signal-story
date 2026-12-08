// Opt-in proof capture for the pixel harness. Active only when SS_PROOF_DIR is set (CI never sets it).
// The visual spec calls captureProof() for every comparison, pass or fail. It writes, into the proof dir:
//   <id>.ref.png, <id>.actual.png, <id>.diff.png   the board crop, the gallery render and the pixelmatch diff
//   results.jsonl                                   one JSON line per comparison
//   stories.json                                    every story (written once per run by writeStoryIndex)
// tests.jsonl (every other test result) is written by packages/ui/test/proof-reporter.mjs.
// tools/proof/build-proof-data.mjs turns this directory into the data the proof page reads.
import { appendFileSync, copyFileSync, existsSync, mkdirSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";

/** The family of a story: the first segment of its id (`buttons-variant-primary` is `buttons`). */
export function familyOf(id) {
  return String(id).split("-")[0] ?? "";
}

/** The proof dir from the environment, or undefined when capture is off (unset or empty). */
export function proofDirFromEnv(env = process.env) {
  const dir = env.SS_PROOF_DIR;
  return dir ? path.resolve(dir) : undefined;
}

/** Files a capture run makes in the proof dir. clearProofDir removes exactly these and nothing else. */
const OWNED = [/\.ref\.png$/, /\.actual\.png$/, /\.diff\.png$/, /^results\.jsonl$/, /^tests\.jsonl$/, /^stories\.json$/];

/** Empties the proof dir of the files a capture run makes (and creates the dir). Other files are left alone. */
export function clearProofDir(dir) {
  mkdirSync(dir, { recursive: true });
  for (const name of readdirSync(dir)) {
    if (OWNED.some((re) => re.test(name))) rmSync(path.join(dir, name), { force: true });
  }
}

/**
 * Records one comparison. Returns the JSON line written, or null when capture is off.
 * @param {{
 *   dir: string | undefined,
 *   story: { id: string, ref?: { board: string, nth?: number } },
 *   refPng: Buffer,
 *   actualPng: Buffer,
 *   result: { width: number, height: number, diffPixels: number, ratio: number, pass: boolean, reason?: string, actualSize?: { width: number, height: number } },
 *   diffPath?: string,
 *   ink?: number | null,
 *   inkPass?: boolean,
 * }} input
 *   `diffPath` is the diff PNG compare.mjs wrote for the check (absent on a size mismatch).
 *   `ink` is the actual/ref ink mass ratio (null when the ref has no ink), `inkPass` whether it is within tolerance.
 */
export function captureProof({ dir, story, refPng, actualPng, result, diffPath, ink = null, inkPass = true }) {
  if (!dir) return null;
  mkdirSync(dir, { recursive: true });
  const id = story.id;
  writeFileSync(path.join(dir, `${id}.ref.png`), refPng);
  writeFileSync(path.join(dir, `${id}.actual.png`), actualPng);
  const hasDiff = result.reason !== "size" && diffPath && existsSync(diffPath);
  if (hasDiff) copyFileSync(diffPath, path.join(dir, `${id}.diff.png`));
  const line = {
    id,
    family: familyOf(id),
    board: story.ref?.board ?? null,
    nth: story.ref?.nth ?? 0,
    ratio: result.ratio,
    diffPixels: result.diffPixels,
    ink,
    width: result.width,
    height: result.height,
    pass: result.pass && inkPass,
    pixelPass: result.pass,
    ...(result.reason ? { reason: result.reason } : {}),
    ...(result.reason === "size" && result.actualSize ? { actualWidth: result.actualSize.width, actualHeight: result.actualSize.height } : {}),
  };
  // One short line per write: appends of this size do not interleave between the parallel workers.
  appendFileSync(path.join(dir, "results.jsonl"), `${JSON.stringify(line)}\n`);
  return line;
}

/**
 * Writes stories.json: every story the run knows, so the builder can count stories without a ref.
 * @param {string | undefined} dir
 * @param {{ id: string, surface: string, width: number, ref?: { board: string, nth?: number } }[]} stories
 */
export function writeStoryIndex(dir, stories) {
  if (!dir) return false;
  mkdirSync(dir, { recursive: true });
  const rows = stories.map((s) => ({
    id: s.id,
    family: familyOf(s.id),
    surface: s.surface,
    width: s.width,
    hasRef: Boolean(s.ref),
    board: s.ref?.board ?? null,
    nth: s.ref?.nth ?? 0,
  }));
  writeFileSync(path.join(dir, "stories.json"), JSON.stringify(rows));
  return true;
}
