// Pixel and copy check for the client portal screens, in a browser (Chromium), against fixture data. For every entry in
// harness/registry.ts it opens the harness at 390 x 844, screenshots the screen, crops the same board from ui-refs/html
// in the same Chromium and compares pixels (0.1%) and the visible copy word for word. The check itself is shared with
// the desktop: tools/pixel/ss-check-screen.ts. This file lists the registry and the pinned limits.
// Run through `pnpm -C portals/client test:screens [--grep Board]`.
import path from "node:path";
import { expect, test } from "@playwright/test";
import { checkScreen } from "../../../../tools/pixel/ss-check-screen.ts";
import { limitFor } from "../../../../tools/pixel/ss-limits.mjs";
import { boardViewport } from "../../../../tools/pixel/ss-screen-checks.ts";
import { REF_SELECTORS, SCREENS } from "../../harness/registry.ts";

/**
 * Screens are held to 0.1% differing pixels. A screen gets a looser limit, never above 0.5%, only by a named entry
 * here with a one-line reason. Do not copy an entry as a precedent.
 * Example: "client/Map": { maxRatio: 0.003, reason: "map tiles anti-alias differently on each GPU" },
 */
const PINNED: Record<string, { maxRatio: number; reason: string }> = {
  "client/CallBack": {
    maxRatio: 0.002,
    reason:
      'board draws the link chip "I need a person" 47 high (an <a> with content-box sizing), every other chip 44; the library draws all chips 44',
  },
  "client/CallDone": {
    maxRatio: 0.0025,
    reason:
      'board draws the link chip "Back to my website" 47 high (an <a> with content-box sizing), the button chip 44; the library draws both 44',
  },
  "client/ChatPerson": {
    maxRatio: 0.002,
    reason:
      'board draws the link chip "Ok, let me start" 47 high (an <a> with content-box sizing), the button chip 44; the library draws both 44',
  },
  "client/Invoice": {
    maxRatio: 0.0025,
    reason:
      "board draws the Save as PDF icon 18 with 6 before the words, the library button draws it 20 with 8",
  },
};
const registered = Object.keys(SCREENS);

const HARNESS_ORIGIN = `http://127.0.0.1:${process.env.SS_CLIENT_PORT ?? "5643"}/`;
const diffDir = path.resolve(import.meta.dirname, "../../test-results/diffs");

test.describe("screens client", () => {
  test.use({ viewport: boardViewport("client"), deviceScaleFactor: 1 });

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
