// Pixel and copy check for the entrepreneur portal screens, in a browser (Chromium), against fixture data. For every entry in
// harness/registry.ts it opens the harness at 390 x 844, screenshots the screen, crops the same board from ui-refs/html
// in the same Chromium and compares pixels (0.1%) and the visible copy word for word. The check itself is shared with
// the desktop: tools/pixel/ss-check-screen.ts. This file lists the registry and the pinned limits.
// Run through `pnpm -C portals/entrepreneur test:screens [--grep Board]`.
import path from "node:path";
import { expect, test } from "@playwright/test";
import { checkScreen } from "../../../../tools/pixel/ss-check-screen.ts";
import { limitFor } from "../../../../tools/pixel/ss-limits.mjs";
import { boardViewport } from "../../../../tools/pixel/ss-screen-checks.ts";
import { REF_SELECTORS, SCREENS } from "../../harness/registry.ts";

/**
 * Screens are held to 0.1% differing pixels. A screen gets a looser limit, never above 0.5%, only by a named entry
 * here with a one-line reason. Do not copy an entry as a precedent.
 * Example: "entrepreneur/Map": { maxRatio: 0.003, reason: "map tiles anti-alias differently on each GPU" },
 */
const PINNED: Record<string, { maxRatio: number; reason: string }> = {};
const registered = Object.keys(SCREENS);

const HARNESS_ORIGIN = `http://127.0.0.1:${process.env.SS_ENTREPRENEUR_PORT ?? "5644"}/`;
const diffDir = path.resolve(import.meta.dirname, "../../test-results/diffs");

test.describe("screens entrepreneur", () => {
  test.use({ viewport: boardViewport("entrepreneur"), deviceScaleFactor: 1 });

  for (const key of registered) {
    test(`matches board: ${key}`, async ({ page, browser }) => {
      await checkScreen({
        page,
        browser,
        expect,
        key,
        url: `/harness/?screen=${encodeURIComponent(key)}`,
        harnessOrigin: HARNESS_ORIGIN,
        maxRatio: limitFor(key, PINNED, registered),
        diffDir,
        refSelector: REF_SELECTORS[key],
      });
    });
  }
});
