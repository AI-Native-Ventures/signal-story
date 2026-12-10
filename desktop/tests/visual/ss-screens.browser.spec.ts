// Pixel check for Signal Story screens, in a browser (Chromium), against fixture data.
// For every entry in the screen registry: open the harness, screenshot the screen, crop the same board from
// ui-refs/html with the Phase 0 tools, and compare pixels (0.1%) and copy. The check itself is shared with the portals:
// tools/pixel/ss-check-screen.ts. This file lists the registry and the pinned limits.
// Run through `pnpm -C desktop test:screens` (scripts/test-ss-screens.mjs): it handles --changed and --grep.
import path from "node:path";
import { expect, test } from "@playwright/test";
import { checkScreen } from "../../../tools/pixel/ss-check-screen.ts";
import { limitFor } from "../../../tools/pixel/ss-limits.mjs";
import { boardViewport } from "../../../tools/pixel/ss-screen-checks.ts";
import { REF_SELECTORS, SCREENS } from "../../src/ss/harness/screens.ts";

/**
 * Screens are held to 0.1% differing pixels (the spec allows 0.5%; on a 1440 wide board that is thousands of pixels).
 * A screen gets a looser limit, never above 0.5%, only by a named entry here with a one-line reason. Do not copy an entry as a precedent.
 * Example: "admin/Map": { maxRatio: 0.003, reason: "map tiles anti-alias differently on each GPU" },
 */
const PINNED: Record<string, { maxRatio: number; reason: string }> = {
  "admin/AddLead": {
    maxRatio: 0.004,
    reason:
      "temporary until the board is redrawn (R33): it draws Add lead orange beside the duplicate notice, the screen is disabled (grey)",
  },
  // Temporary: the board draws Send ready (orange) on an empty box, the screen draws it disabled (0.155% measured).
  "admin/Messages": {
    maxRatio: 0.002,
    reason:
      "until the admin/Messages board redraws Send disabled (docs board batch 6, item 42)",
  },
  // The note box is the library TextArea at 15/400. The TrialReview board draws its textarea at 15/500 (0.19% measured), and so does the
  // PreviewReview board, so not every other board uses 400. Both go on the owner's board-correction list (redraw at 400); drop this pin after.
  "admin/TrialReview": {
    maxRatio: 0.002,
    reason:
      "R110: board textarea weight 500 vs library 400; board correction pending",
  },
};
const registered = Object.keys(SCREENS);

const HARNESS_ORIGIN = `http://127.0.0.1:${process.env.SS_HARNESS_PORT ?? "5611"}/`;
const diffDir = path.resolve(
  import.meta.dirname,
  "../../test-results/ss-screens/diffs",
);

// `pnpm test:screens --changed` and SS_SCREENS=a/B,c/D narrow the run to these entries.
const only = process.env.SS_SCREENS
  ? new Set(process.env.SS_SCREENS.split(",").filter(Boolean))
  : null;
const keys = Object.keys(SCREENS).filter((key) => !only || only.has(key));

for (const surface of ["admin", "client", "entrepreneur"] as const) {
  const inSurface = keys.filter((key) => key.startsWith(`${surface}/`));
  if (inSurface.length === 0) continue;
  test.describe(`screens ${surface}`, () => {
    test.use({ viewport: boardViewport(surface), deviceScaleFactor: 1 });

    for (const key of inSurface) {
      test(`matches board: ${key}`, async ({ page, browser }) => {
        await checkScreen({
          page,
          browser,
          expect,
          key,
          url: `/ss-harness.html?screen=${encodeURIComponent(key)}`,
          harnessOrigin: HARNESS_ORIGIN,
          maxRatio: limitFor(key, PINNED, registered),
          diffDir,
          refSelector: REF_SELECTORS[key],
        });
      });
    }
  });
}
