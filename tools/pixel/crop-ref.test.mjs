import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "node:test";
import { cropRef } from "./crop-ref.mjs";
import { pngSize } from "./png-helpers.mjs";

function board(html) {
  const dir = mkdtempSync(path.join(tmpdir(), "pixel-"));
  mkdirSync(path.join(dir, "admin"));
  writeFileSync(
    path.join(dir, "admin", "Frac.html"),
    `<!doctype html><html><body style="margin:0;width:1440px;position:relative;height:3000px">${html}</body></html>`,
  );
  return dir;
}

const box = (id, left, top, width, height) =>
  `<div id="${id}" style="position:absolute;left:${left}px;top:${top}px;width:${width}px;height:${height}px;background:#FF6709"></div>`;

test("cropRef at a fractional left crops the snapped box, same size as at a whole pixel", async () => {
  // Chrome paints this box from round(147.75) = 148 to round(295.5) = 296: 148 wide.
  // Playwright's own element screenshot would grow it outward to 147 to 296, 149 wide.
  const dir = board(`${box("frac", 147.75, 10, 147.75, 20)}${box("whole", 0, 60, 147.75, 20)}`);
  try {
    const frac = await cropRef({ surface: "admin", board: "Frac", selector: "#frac", htmlRoot: dir });
    const whole = await cropRef({ surface: "admin", board: "Frac", selector: "#whole", htmlRoot: dir });
    assert.deepEqual(pngSize(frac), { width: 148, height: 20 });
    assert.deepEqual(pngSize(whole), { width: 148, height: 20 });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("cropRef gives the same size wherever the element's left edge falls", async () => {
  // A 147.75 wide box paints 148 wide at left 0 but only 147 wide at left 147.6 (round(147.6) = 148 to
  // round(295.35) = 295). The crop moves the page by the fractional offset first, so both crop to 148.
  const dir = board(`${box("a", 0, 10, 147.75, 20)}${box("b", 147.6, 60, 147.75, 20)}${box("c", 300.4, 110, 147.75, 20)}`);
  try {
    const sizes = [];
    for (const id of ["a", "b", "c"]) {
      sizes.push(pngSize(await cropRef({ surface: "admin", board: "Frac", selector: `#${id}`, htmlRoot: dir })));
    }
    assert.deepEqual(sizes, [
      { width: 148, height: 20 },
      { width: 148, height: 20 },
      { width: 148, height: 20 },
    ]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("cropRef at a fractional top snaps both edges", async () => {
  // 10.4 to 30.9 paints from row 10 to row 31: 21 high.
  const dir = board(box("frac", 20.5, 10.4, 30, 20.5));
  try {
    const png = await cropRef({ surface: "admin", board: "Frac", selector: "#frac", htmlRoot: dir });
    assert.deepEqual(pngSize(png), { width: 30, height: 21 });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("cropRef crops an element below the first screen", async () => {
  const dir = board(box("low", 30.25, 2000.5, 50, 40));
  try {
    const png = await cropRef({ surface: "admin", board: "Frac", selector: "#low", htmlRoot: dir });
    assert.deepEqual(pngSize(png), { width: 50, height: 40 });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
