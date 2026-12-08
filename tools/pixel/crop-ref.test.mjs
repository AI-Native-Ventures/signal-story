import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "node:test";
import { chromium } from "playwright";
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

test("cropRef with pinWidth sets the element's width, whatever the flex row would give it", async () => {
  // A search box that fills the space its sibling leaves, with a 1px border and 16px padding. The sibling's width
  // stands for the width of a toggle's text, which differs between platforms.
  const row = (sibling) =>
    `<div style="position:absolute;left:0;top:10px;width:600px;display:flex"><label id="box" style="flex:1 1 360px;height:30px;padding:0 16px;border:1px solid #0B0B0E;box-sizing:content-box;background:#fff"></label><span style="flex:none;width:${sibling}px;height:30px"></span></div>`;
  const wide = board(row(200));
  const narrow = board(row(250));
  try {
    const args = { surface: "admin", board: "Frac", selector: "#box" };
    // Not pinned: the width follows the sibling.
    assert.deepEqual(pngSize(await cropRef({ ...args, htmlRoot: wide })), { width: 400, height: 32 });
    assert.deepEqual(pngSize(await cropRef({ ...args, htmlRoot: narrow })), { width: 350, height: 32 });
    // Pinned: one width on both boards, border and padding included (border-box).
    assert.deepEqual(pngSize(await cropRef({ ...args, htmlRoot: wide, pinWidth: 300 })), { width: 300, height: 32 });
    assert.deepEqual(pngSize(await cropRef({ ...args, htmlRoot: narrow, pinWidth: 300 })), { width: 300, height: 32 });
    // A pin wider than the flex row would give also holds (flex: none, so it does not shrink or grow back).
    assert.deepEqual(pngSize(await cropRef({ ...args, htmlRoot: wide, pinWidth: 440 })), { width: 440, height: 32 });
  } finally {
    rmSync(wide, { recursive: true, force: true });
    rmSync(narrow, { recursive: true, force: true });
  }
});

test("cropRef with pinWidth keeps a border-box element's height too", async () => {
  const dir = board(
    `<div style="position:absolute;left:0;top:10px;width:600px;display:flex"><label id="box" style="flex:1 1 360px;height:30px;padding:0 16px;border:1px solid #0B0B0E;box-sizing:border-box;background:#fff"></label><span style="flex:none;width:200px;height:30px"></span></div>`,
  );
  try {
    const png = await cropRef({ surface: "admin", board: "Frac", selector: "#box", pinWidth: 300, htmlRoot: dir });
    assert.deepEqual(pngSize(png), { width: 300, height: 30 });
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

test("cropRef in a browser passed in gives the same pixels, leaves that browser open and the next crop clean", async () => {
  const dir = board(`${box("frac", 147.75, 10.5, 147.75, 20)}${box("whole", 0, 60, 90, 20)}`);
  const shared = await chromium.launch();
  try {
    const own = { frac: await cropRef({ surface: "admin", board: "Frac", selector: "#frac", htmlRoot: dir }) };
    own.whole = await cropRef({ surface: "admin", board: "Frac", selector: "#whole", htmlRoot: dir });
    // The fractional box is cropped first: its offset shift must not leak into the crop after it.
    const frac = await cropRef({ surface: "admin", board: "Frac", selector: "#frac", htmlRoot: dir, browser: shared });
    const whole = await cropRef({ surface: "admin", board: "Frac", selector: "#whole", htmlRoot: dir, browser: shared });
    assert.ok(frac.equals(own.frac), "fractional crop differs in a shared browser");
    assert.ok(whole.equals(own.whole), "whole-pixel crop after a shifted one differs in a shared browser");
    assert.equal(shared.isConnected(), true, "cropRef closed a browser it was given");
    assert.equal(shared.contexts().length, 0, "cropRef left a context open in a browser it was given");
  } finally {
    await shared.close();
    rmSync(dir, { recursive: true, force: true });
  }
});
