import { mkdirSync, readdirSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import type { Story } from "../gallery/types.ts";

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

/** Where a story's diff PNG goes. packages/ui/test-results/ is git-ignored. */
export function diffPath(id: string): string {
  const dir = path.join(uiRoot, "test-results", "diffs");
  mkdirSync(dir, { recursive: true });
  return path.join(dir, `${id}.png`);
}
