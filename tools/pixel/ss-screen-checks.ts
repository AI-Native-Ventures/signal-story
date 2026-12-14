// The pieces of the screen pixel check that have their own tests (ss-harness.browser.spec.ts): how the screen's copy
// is read, how a board is measured, and what size the page is when the screen is drawn.
import path from "node:path";
import { pathToFileURL } from "node:url";
import type { Browser } from "@playwright/test";
import { WIDTHS } from "./ss-widths.ts";

const repoRoot = path.resolve(import.meta.dirname, "../..");

/** The viewport a board is read in (the same as tools/pixel/crop-ref.mjs): admin 1440 x 900, phone boards 390 x 844. */
export function boardViewport(surface: string) {
  return {
    width: WIDTHS[surface] ?? 1440,
    height: surface === "admin" ? 900 : 844,
  };
}

/**
 * The viewport a screen is drawn in: the surface's page width (admin 1440, phone 390) and the board element's own
 * height, so a frame that is `100vh` tall (AdminShell) is as tall as the board it is checked against, whatever that
 * height is (880, 784, 1100).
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
 * only pattern. An element counts as hidden only when ALL hold: overflow hidden, a box of at most 1px by 1px, and a
 * clip that leaves nothing (`clip: rect(0 0 0 0)` on a positioned box, or a `clip-path: inset()` that covers the box,
 * such as inset(50%)). The library draws such words on purpose (the lead word of a Notice, a hidden table header), so
 * the board never has them. Found from computed style, not from class names, so any new sr-only class works.
 * A fixed child escapes the clip of its 1px parent, so text of a position:fixed descendant whose own box is bigger
 * than 1px by 1px and inside the viewport stays: it is on screen, so it is copy. Words only a person can see are never
 * dropped; a 1px box that clips nothing (overflow visible, or a big clip window) is not hidden.
 * Runs inside the page (`locator.evaluate(visibleCopy, true)`), so it must not use anything outside itself.
 */
export function visibleCopy(el: Element, ignoreHidden = false) {
  type Saved = { node: HTMLElement; value: string; priority: string };
  const hidden: Saved[] = [];
  const shown: Saved[] = [];
  const hiddenRoots: HTMLElement[] = [];
  const shownRoots: HTMLElement[] = [];
  const save = (node: HTMLElement): Saved => ({
    node,
    value: node.style.getPropertyValue("visibility"),
    priority: node.style.getPropertyPriority("visibility"),
  });
  const numbers = (text: string) =>
    (text.match(/-?\d*\.?\d+/g) ?? []).map(Number);
  /** A clip that shows nothing of a box this size. */
  const clipsEverything = (
    style: CSSStyleDeclaration,
    box: DOMRect,
  ): boolean => {
    const positioned =
      style.position === "absolute" || style.position === "fixed";
    if (positioned && style.clip.startsWith("rect(")) {
      const [top = 0, right = 0, bottom = 0, left = 0] = numbers(style.clip);
      if (bottom - top <= 0 || right - left <= 0) return true;
    }
    if (style.clipPath.startsWith("inset(")) {
      const inner = style.clipPath.slice(6, -1).split(/\s+round\s+/)[0] ?? "";
      const parts = inner.trim().split(/\s+/);
      const [t, r = t, b = t, l = r] = parts;
      const side = (value: string | undefined, size: number) => {
        const n = Number.parseFloat(value ?? "0");
        if (Number.isNaN(n)) return 0;
        if (size <= 0) return 1;
        return value?.endsWith("%") ? n / 100 : n / size;
      };
      const rows = side(t, box.height) + side(b, box.height);
      const columns = side(l, box.width) + side(r, box.width);
      if (rows >= 0.999 || columns >= 0.999) return true;
    }
    return false;
  };
  /** A box that makes a position:fixed descendant lay out against it instead of the viewport. */
  const holdsFixed = (style: CSSStyleDeclaration) =>
    style.transform !== "none" ||
    style.filter !== "none" ||
    style.perspective !== "none" ||
    /paint|layout|strict|content/.test(style.contain) ||
    /transform|filter|perspective/.test(style.willChange);
  const onScreen = (node: Element) => {
    const range = document.createRange();
    range.selectNodeContents(node);
    return [...range.getClientRects()].some(
      (r) =>
        r.width > 1 &&
        r.height > 1 &&
        r.right > 0 &&
        r.bottom > 0 &&
        r.left < window.innerWidth &&
        r.top < window.innerHeight,
    );
  };

  if (ignoreHidden) {
    for (const node of el.querySelectorAll<HTMLElement>("*")) {
      const style = getComputedStyle(node);
      const clipped = (v: string) => v === "hidden" || v === "clip";
      if (!clipped(style.overflowX) || !clipped(style.overflowY)) continue;
      const box = node.getBoundingClientRect();
      if (box.width > 1.01 || box.height > 1.01) continue;
      if (!clipsEverything(style, box)) continue;
      hiddenRoots.push(node);
      hidden.push(save(node));
      // What a fixed descendant shows on screen is not hidden by this box, unless the box holds fixed boxes itself.
      if (holdsFixed(style)) continue;
      for (const inner of node.querySelectorAll<HTMLElement>("*")) {
        if (getComputedStyle(inner).position !== "fixed") continue;
        let held = false;
        for (
          let up = inner.parentElement;
          up && up !== node;
          up = up.parentElement
        )
          if (holdsFixed(getComputedStyle(up))) held = true;
        if (!held && onScreen(inner)) {
          shownRoots.push(inner);
          shown.push(save(inner));
        }
      }
    }
  }
  // Insertion sits inside the same try as the removal below, so a throw halfway through inserting a field's words
  // still takes the nodes already inserted back out.
  const inserted: Text[] = [];
  try {
    // visibility takes the words out of innerText and moves nothing: the boxes keep their place.
    for (const { node } of hidden)
      node.style.setProperty("visibility", "hidden", "important");
    for (const { node } of shown)
      node.style.setProperty("visibility", "visible", "important");
    // A field's words go where the field is, so a board that draws a code box as a letter in a span (the OTP digits)
    // reads in the same order as a screen that draws it as an input.
    for (const f of el.querySelectorAll("input, textarea")) {
      if (
        hiddenRoots.some((root) => root.contains(f)) &&
        !shownRoots.some((root) => root.contains(f))
      )
        continue;
      const words =
        (f as HTMLInputElement).value || (f as HTMLInputElement).placeholder;
      if (!words || !f.parentNode) continue;
      const node = document.createTextNode(` ${words} `);
      f.parentNode.insertBefore(node, f);
      inserted.push(node);
    }
    return (el as HTMLElement).innerText;
  } finally {
    for (const node of inserted) node.remove();
    for (const { node, value, priority } of [...shown, ...hidden]) {
      if (value) node.style.setProperty("visibility", value, priority);
      else node.style.removeProperty("visibility");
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
