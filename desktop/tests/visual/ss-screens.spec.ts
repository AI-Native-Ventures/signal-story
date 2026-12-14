// Pixel check of Signal Story screens in the REAL app: Electron main process, renderer and native host, talking to the
// fixture server (tools/fixture-server) instead of a relay. The browser check (ss-screens.browser.spec.ts) draws a
// screen in a harness; this one proves the same board is what the shipped app shows, route, gate and all.
//
//   pnpm -C desktop build:ss-e2e-host   (once: the native host without the OS key store)
//   pnpm -C desktop test:ss-app
//
// Each entry names a board and the route the app must be on. A screen the app cannot reach by that route fails here.
import { mkdirSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { expect, test } from "@playwright/test";
import { startFixtureServer } from "../../../tools/fixture-server/server.mjs";
import {
  comparePng,
  describeComparison,
} from "../../../tools/pixel/compare.mjs";
import { renderRefs } from "../../../tools/refs/render-refs.mjs";
import { launchApp } from "../helpers/ssApp";

const repoRoot = path.resolve(import.meta.dirname, "../../..");
const MAX_RATIO = 0.001;

/** The screens the real app is held to. Add a line when a screen has a route the app can reach. */
const SCREENS: { board: string; route: string }[] = [
  { board: "admin/SignIn", route: "/signin" },
  { board: "admin/Main", route: "/" },
];

const diffDir = path.resolve(
  import.meta.dirname,
  "../../test-results/ss-app/diffs",
);

function boardSize(board: string) {
  const html = readFileSync(
    path.join(repoRoot, "ui-refs/html", `${board}.html`),
    "utf8",
  );
  const match = /<meta name="board-size" content="(\d+)x(\d+)">/.exec(html);
  if (!match) throw new Error(`${board}: no board-size meta`);
  return { width: Number(match[1]), height: Number(match[2]) };
}

for (const { board, route } of SCREENS) {
  test(`the app shows board ${board} at ${route}`, async () => {
    test.setTimeout(180_000);
    // The fixture server is a test tool and refuses to start without this.
    process.env.SS_FIXTURES = "1";
    const fixture = await startFixtureServer({ board });
    const refsDir = mkdtempSync(path.join(os.tmpdir(), "ss-refs-"));
    const app = await launchApp({ apiBase: fixture.url });
    try {
      const size = boardSize(board);
      await app.resizeContent(size.width, size.height);

      await app.page.waitForFunction(
        (wanted) => window.location.hash === `#${wanted}`,
        route,
        { timeout: 30_000 },
      );
      await app.page.evaluate(() => document.fonts.ready);
      await app.page.evaluate(() =>
        Promise.all(
          [...document.images].map((img) =>
            img.decode().catch(() => undefined),
          ),
        ),
      );
      const actual = await app.page.screenshot({
        fullPage: true,
        animations: "disabled",
        caret: "hide",
        // A Retina screen draws two device pixels per CSS pixel; the board is drawn at one.
        scale: "css",
      });

      const [ref] = await renderRefs({ out: refsDir, only: [board] });
      const refPng = readFileSync(ref.pngPath);
      mkdirSync(diffDir, { recursive: true });
      const id = board.replace("/", "-");
      const result = comparePng(refPng, actual, {
        maxRatio: MAX_RATIO,
        diffOut: path.join(diffDir, `${id}.png`),
      });
      const message = result.pass
        ? ""
        : describeComparison(result, refPng, actual, { dir: diffDir, id });
      expect(result, message).toMatchObject({ pass: true });
    } finally {
      await app.close();
      await fixture.close();
      rmSync(refsDir, { recursive: true, force: true });
    }
  });
}
