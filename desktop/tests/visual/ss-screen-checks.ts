// The pieces of the screen pixel check that have their own tests (ss-harness.browser.spec.ts): how the screen's copy
// is read, how a board is measured, and what size the page is when the screen is drawn.
import path from "node:path";
import { pathToFileURL } from "node:url";
import type { Browser } from "@playwright/test";

const repoRoot = path.resolve(import.meta.dirname, "../../..");

/** Page width per surface: admin boards are 1440 wide, phone boards (client, entrepreneur) 390. */
const WIDTHS: Record<string, number> = {
  admin: 1440,
  client: 390,
  entrepreneur: 390,
};

/** The viewport a board is read in (the same as tools/pixel/crop-ref.mjs): admin 1440 x 900, phone boards 390 x 844. */
export function boardViewport(surface: string) {
  return {
    width: WIDTHS[surface] ?? 1440,
    height: surface === "admin" ? 900 : 844,
  };
}

/**
 * The viewport a screen is drawn in: the board's width and the board's own height, so a frame that is `100vh` tall
 * (AdminShell) is as tall as the board it is checked against, whatever that height is (880, 784, 1100).
 */
export function screenViewport(surface: string, boardHeight: number) {
  return {
    width: WIDTHS[surface] ?? 1440,
    height: Math.max(1, Math.round(boardHeight)),
  };
}

/**
 * The text a person can read in an element: its innerText plus the placeholder (or value) of its fields.
 * `ignoreHidden` (the screen side only) leaves out text inside visually hidden elements, the standard screen reader
 * only pattern: out of the flow (position absolute or fixed), no bigger than 1px each way, and clipped away (overflow
 * hidden, `clip` or `clip-path`). The library draws such words on purpose (the lead word of a Notice, a hidden table
 * header), so the board never has them. Found from computed style, not from class names, so any new sr-only class works.
 * Runs inside the page (`locator.evaluate(visibleCopy, true)`), so it must not use anything outside itself.
 */
export function visibleCopy(el: Element, ignoreHidden = false) {
  const hidden: { node: HTMLElement; value: string; priority: string }[] = [];
  if (ignoreHidden) {
    for (const node of el.querySelectorAll<HTMLElement>("*")) {
      const style = getComputedStyle(node);
      if (style.position !== "absolute" && style.position !== "fixed") continue;
      const box = node.getBoundingClientRect();
      if (box.width > 1 || box.height > 1) continue;
      const clipped =
        style.overflow === "hidden" ||
        (style.clip !== "auto" && style.clip !== "") ||
        (style.clipPath !== "none" && style.clipPath !== "");
      if (!clipped) continue;
      hidden.push({
        node,
        value: node.style.getPropertyValue("display"),
        priority: node.style.getPropertyPriority("display"),
      });
    }
  }
  try {
    // display: none takes the words out of innerText; the box was out of the layout already, so nothing moves.
    for (const { node } of hidden)
      node.style.setProperty("display", "none", "important");
    const fields = [...el.querySelectorAll("input, textarea")]
      .map(
        (f) =>
          (f as HTMLInputElement).value || (f as HTMLInputElement).placeholder,
      )
      .filter(Boolean);
    return [(el as HTMLElement).innerText, ...fields].join(" ");
  } finally {
    for (const { node, value, priority } of hidden) {
      if (value) node.style.setProperty("display", value, priority);
      else node.style.removeProperty("display");
    }
  }
}

/**
 * Open a board file in `browser` and read the element the screen draws: its visible copy and its pixel size. Read in
 * the same Chromium that crops it. `file` defaults to ui-refs/html/<surface>/<board>.html.
 */
export async function readBoard(
  browser: Browser,
  args: {
    surface: string;
    board: string;
    selector: string;
    nth?: number;
    file?: string;
  },
) {
  const context = await browser.newContext({
    viewport: boardViewport(args.surface),
    deviceScaleFactor: 1,
  });
  try {
    const page = await context.newPage();
    await page.route("**/*", (route) =>
      route.request().url().startsWith("file:")
        ? route.continue()
        : route.abort(),
    );
    const file =
      args.file ??
      path.join(
        repoRoot,
        "ui-refs",
        "html",
        args.surface,
        `${args.board}.html`,
      );
    await page.goto(pathToFileURL(file).href);
    const target = page.locator(args.selector).nth(args.nth ?? 0);
    const copy = await target.evaluate(visibleCopy, false);
    // The size snappedScreenshot crops: round(right) - round(left) by round(bottom) - round(top).
    const size = await target.evaluate((el) => {
      const r = el.getBoundingClientRect();
      return {
        width:
          Math.round(r.right + window.scrollX) -
          Math.round(r.left + window.scrollX),
        height:
          Math.round(r.bottom + window.scrollY) -
          Math.round(r.top + window.scrollY),
      };
    });
    return { copy, ...size };
  } finally {
    await context.close();
  }
}
