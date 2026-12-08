import { mkdirSync, readdirSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import type { Page } from "@playwright/test";
import { PNG } from "pngjs";
import type { Story } from "../gallery/types.ts";
import { GALLERY_PORT } from "./gallery-port.ts";

const uiRoot = path.resolve(import.meta.dirname, "..");
const storiesDir = path.join(uiRoot, "gallery", "stories");

/** Viewports match tools/pixel/crop-ref.mjs: admin 1440 x 900, phone 390 x 844, device scale factor 1. */
export const viewports = {
  admin: { width: 1440, height: 900 },
  phone: { width: 390, height: 844 },
} as const;

/**
 * Every story from gallery/stories/*.stories.tsx. `SS_STORY_FILES` (comma separated file names, set by
 * scripts/test-visual.mjs for `--changed`) narrows the list to those story files.
 */
export async function allStories(): Promise<Story[]> {
  const only = process.env.SS_STORY_FILES;
  const wanted = new Set((only ?? "").split(",").filter(Boolean));
  const files = readdirSync(storiesDir)
    .filter((f) => f.endsWith(".stories.tsx") && (!only || wanted.has(f)))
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

/**
 * Catches what pixelmatch (antialiasing ignored) lets through, such as a stroke a quarter pixel too thick.
 * Returns null when the ink masses agree within 3%, else a message with both numbers.
 */
export function inkMismatch(refPng: Buffer, actualPng: Buffer): string | null {
  const ref = inkMass(refPng);
  const actual = inkMass(actualPng);
  const ok = ref === 0 ? actual === 0 : Math.abs(actual / ref - 1) <= INK_TOLERANCE;
  if (ok) return null;
  const ratio = ref === 0 ? "n/a" : (actual / ref).toFixed(3);
  return `reason ink: ref ${ref.toFixed(1)}, actual ${actual.toFixed(1)}, ratio ${ratio} (limit ${INK_TOLERANCE * 100}%)`;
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

/** Where a story's diff PNG goes. packages/ui/test-results/ is git-ignored. */
export function diffPath(id: string): string {
  const dir = path.join(uiRoot, "test-results", "diffs");
  mkdirSync(dir, { recursive: true });
  return path.join(dir, `${id}.png`);
}
