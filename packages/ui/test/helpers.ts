import { mkdirSync, readdirSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import type { Page } from "@playwright/test";
import { PNG } from "pngjs";
import { comparePng, describeComparison } from "../../../tools/pixel/compare.mjs";
import { captureProof as writeProof, proofDirFromEnv, writeStoryIndex } from "../../../tools/pixel/proof-capture.mjs";
import type { Story } from "../gallery/types.ts";
import { GALLERY_PORT } from "./gallery-port.ts";

const uiRoot = path.resolve(import.meta.dirname, "..");
const storiesDir = path.join(uiRoot, "gallery", "stories");

/** Viewports match tools/pixel/crop-ref.mjs: admin 1440 x 900, phone 390 x 844, device scale factor 1. */
export const viewports = {
  admin: { width: 1440, height: 900 },
  phone: { width: 390, height: 844 },
} as const;

/** The story files named by `SS_STORY_FILES` (comma separated, set by scripts/test-visual.mjs), or null for a full run. */
export function narrowedFiles(): Set<string> | null {
  const only = process.env.SS_STORY_FILES;
  const wanted = new Set((only ?? "").split(",").filter(Boolean));
  return only ? wanted : null;
}

async function loadStories(wanted: Set<string> | null): Promise<Story[]> {
  const files = readdirSync(storiesDir)
    .filter((f) => f.endsWith(".stories.tsx") && (!wanted || wanted.has(f)))
    .sort();
  const all: Story[] = [];
  for (const file of files) {
    const mod = await import(pathToFileURL(path.join(storiesDir, file)).href);
    all.push(...(mod.stories as Story[]));
  }
  const ids = new Set(all.map((s) => s.id));
  if (ids.size !== all.length) throw new Error("duplicate story id");
  return all;
}

/**
 * The stories to test: every story from gallery/stories/*.stories.tsx. `SS_STORY_FILES` (comma separated file names, set by
 * scripts/test-visual.mjs for `--changed` and for the CI plan) narrows the list to those story files.
 */
export async function allStories(): Promise<Story[]> {
  return loadStories(narrowedFiles());
}

/**
 * Every story, whatever `SS_STORY_FILES` says. The gallery always serves all of them, so a hand-written spec that opens a
 * story by id (its own, or one from another family) must look it up here, or a narrowed run throws "no story <id>".
 */
export async function everyStory(): Promise<Story[]> {
  return loadStories(null);
}

/** A lookup by id over a story list that throws when the id does not exist. Pass `everyStory()`, not the narrowed list. */
export function byIdFrom(stories: readonly Story[]): (id: string) => Story {
  return (id) => {
    const story = stories.find((s) => s.id === id);
    if (!story) throw new Error(`no story ${id}`);
    return story;
  };
}

/**
 * True when a run is not narrowed, or when it includes at least one of these story files. A hand-written spec for a
 * family calls `test.skip(!(await familySelected("buttons.stories.tsx")), ...)` at its top, so a run narrowed to other story
 * files skips it cleanly instead of running tests about components nothing changed.
 */
export async function familySelected(...storyFiles: string[]): Promise<boolean> {
  const wanted = narrowedFiles();
  return !wanted || storyFiles.some((f) => wanted.has(f));
}

/** Ink mass of a PNG: the sum over pixels of 255 minus the mean of R, G and B. */
export function inkMass(png: Buffer): number {
  const { data, width, height } = PNG.sync.read(png);
  let sum = 0;
  for (let i = 0; i < width * height * 4; i += 4) {
    sum += 255 - ((data[i] ?? 0) + (data[i + 1] ?? 0) + (data[i + 2] ?? 0)) / 3;
  }
  return sum;
}

export const INK_TOLERANCE = 0.03;

/** Actual ink over ref ink, or null when the ref has none (then both must be blank to agree). */
export function inkRatio(refPng: Buffer, actualPng: Buffer): { ref: number; actual: number; ratio: number | null; ok: boolean } {
  const ref = inkMass(refPng);
  const actual = inkMass(actualPng);
  const ok = ref === 0 ? actual === 0 : Math.abs(actual / ref - 1) <= INK_TOLERANCE;
  return { ref, actual, ratio: ref === 0 ? null : actual / ref, ok };
}

/**
 * Catches what pixelmatch (antialiasing ignored) lets through, such as a stroke a quarter pixel too thick.
 * Returns null when the ink masses agree within 3%, else a message with both numbers.
 */
export function inkMismatch(refPng: Buffer, actualPng: Buffer): string | null {
  const { ref, actual, ratio, ok } = inkRatio(refPng, actualPng);
  if (ok) return null;
  return `reason ink: ref ${ref.toFixed(1)}, actual ${actual.toFixed(1)}, ratio ${ratio === null ? "n/a" : ratio.toFixed(3)} (limit ${INK_TOLERANCE * 100}%)`;
}

const GALLERY_ORIGIN = `http://127.0.0.1:${GALLERY_PORT}/`;

/**
 * Aborts every request that is not to the local gallery, so a story cannot quietly pull from a CDN.
 * Returns the live list of blocked URLs; tests assert it is empty.
 */
export async function blockRemote(page: Page): Promise<string[]> {
  const blocked: string[] = [];
  await page.route("**/*", (route) => {
    const url = route.request().url();
    if (url.startsWith(GALLERY_ORIGIN)) return route.continue();
    blocked.push(url);
    return route.abort();
  });
  return blocked;
}

/** `[data-story]` must hold exactly one element: the screenshot target is its first child. */
export async function assertSingleRoot(page: Page, id: string): Promise<void> {
  const count = await page.locator("[data-story]").evaluate((el) => el.childElementCount);
  if (count !== 1) {
    throw new Error(`story ${id} must render exactly one root element, it rendered ${count}`);
  }
}

/**
 * The arguments for cropRef: the story's ref, with `pinWidth` (a flag on the story) turned into the story's width in px,
 * so the board element is pinned to the width the story declares.
 */
export function cropArgs(story: Pick<Story, "ref" | "width" | "id">) {
  if (!story.ref) throw new Error(`story ${story.id} has no ref`);
  const { pinWidth, ...board } = story.ref;
  return { ...board, pinWidth: pinWidth ? story.width : undefined };
}

/**
 * Compares a board crop with the story screenshot. Returns the result and the failure message for `expect`. A size
 * mismatch saves both crops (`<id>.ref.png`, `<id>.actual.png`) in `dir` and names both sizes in the message.
 */
export function compareStory(id: string, refPng: Buffer, actualPng: Buffer, dir = evidenceDir()) {
  const result = comparePng(refPng, actualPng, { diffOut: diffPath(id) });
  const message = result.pass ? "" : describeComparison(result, refPng, actualPng, { dir, id });
  return { result, message };
}

/** Where a size failure saves both crops (`<id>.ref.png` and `<id>.actual.png`): next to the diffs, in the CI artifact. */
export function evidenceDir(): string {
  return path.dirname(diffPath("_"));
}

/**
 * Opt-in proof capture: when `SS_PROOF_DIR` is set (or `dir` is passed), saves the board crop, the render and the diff
 * for this comparison and appends its numbers to results.jsonl (see tools/pixel/proof-capture.mjs). With the variable
 * unset this does nothing at all: no file, no directory, no ink pass.
 */
export function captureProof(
  story: Pick<Story, "id" | "ref">,
  refPng: Buffer,
  actualPng: Buffer,
  result: ReturnType<typeof comparePng>,
  dir: string | undefined = proofDirFromEnv(),
) {
  if (!dir) return null;
  const ink = inkRatio(refPng, actualPng);
  return writeProof({ dir, story, refPng, actualPng, result, diffPath: diffPath(story.id), ink: ink.ratio, inkPass: ink.ok });
}

/** Opt-in: writes stories.json (every story, with or without a ref) into the proof dir. No-op when unset. */
export function captureStoryIndex(all: Story[], dir: string | undefined = proofDirFromEnv()) {
  return writeStoryIndex(dir, all);
}

/** Where a story's diff PNG goes. packages/ui/test-results/ is git-ignored. */
export function diffPath(id: string): string {
  const dir = path.join(uiRoot, "test-results", "diffs");
  mkdirSync(dir, { recursive: true });
  return path.join(dir, `${id}.png`);
}
