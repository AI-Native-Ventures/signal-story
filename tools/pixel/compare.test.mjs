import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { comparePng, describeComparison } from "./compare.mjs";
import { cropRef } from "./crop-ref.mjs";
import { pngSize, solid, withBlock } from "./png-helpers.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixtures = path.join(here, "fixtures", "html");
const W = 390;
const H = 844;

test("identical images pass with zero diff", () => {
  const r = comparePng(solid(W, H, "#FFFFFF"), solid(W, H, "#FFFFFF"));
  assert.equal(r.diffPixels, 0);
  assert.equal(r.pass, true);
});

test("100 changed pixels on a phone board pass", () => {
  const r = comparePng(solid(W, H, "#FFFFFF"), withBlock(W, H, 10, 10, "#FF6709"));
  assert.equal(r.diffPixels, 100);
  assert.ok(r.ratio < 0.0004);
  assert.equal(r.pass, true);
});

test("2000 changed pixels on a phone board fail", () => {
  const r = comparePng(solid(W, H, "#FFFFFF"), withBlock(W, H, 50, 40, "#FF6709"));
  assert.ok(r.ratio > 0.006);
  assert.equal(r.pass, false);
  assert.equal(r.reason, "pixels");
});

test("different sizes fail with reason size", () => {
  const r = comparePng(solid(W, H, "#FFFFFF"), solid(W, H + 1, "#FFFFFF"));
  assert.equal(r.pass, false);
  assert.equal(r.reason, "size");
});

test("a size failure names both sizes in the result", () => {
  const r = comparePng(solid(W, H, "#FFFFFF"), solid(W + 2, H + 1, "#FFFFFF"));
  assert.equal(r.reason, "size");
  assert.deepEqual(r.refSize, { width: W, height: H });
  assert.deepEqual(r.actualSize, { width: W + 2, height: H + 1 });
});

test("describeComparison on a size failure saves both crops and prints both sizes", () => {
  const dir = mkdtempSync(path.join(tmpdir(), "pixel-"));
  try {
    const ref = solid(W, H, "#FFFFFF");
    const actual = solid(W + 2, H + 1, "#FF6709");
    const out = path.join(dir, "out");
    const message = describeComparison(comparePng(ref, actual), ref, actual, { dir: out, id: "story-a" });
    assert.match(message, /reason size/);
    assert.match(message, new RegExp(`ref ${W}x${H}`));
    assert.match(message, new RegExp(`actual ${W + 2}x${H + 1}`));
    assert.match(message, /story-a\.ref\.png/);
    assert.match(message, /story-a\.actual\.png/);
    assert.deepEqual(pngSize(readFileSync(path.join(out, "story-a.ref.png"))), { width: W, height: H });
    assert.deepEqual(pngSize(readFileSync(path.join(out, "story-a.actual.png"))), { width: W + 2, height: H + 1 });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("describeComparison on a pixel failure keeps the JSON result and saves no crops", () => {
  const dir = mkdtempSync(path.join(tmpdir(), "pixel-"));
  try {
    const ref = solid(W, H, "#FFFFFF");
    const actual = withBlock(W, H, 50, 40, "#FF6709");
    const result = comparePng(ref, actual);
    assert.equal(describeComparison(result, ref, actual, { dir, id: "story-b" }), JSON.stringify(result));
    assert.equal(existsSync(path.join(dir, "story-b.ref.png")), false);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("maxRatio option overrides the 0.005 default", () => {
  const ref = solid(W, H, "#FFFFFF");
  const actual = withBlock(W, H, 50, 40, "#FF6709");
  assert.equal(comparePng(ref, actual).pass, false);
  assert.equal(comparePng(ref, actual, { maxRatio: 0.01 }).pass, true);
});

test("diffOut writes a diff image", () => {
  const dir = mkdtempSync(path.join(tmpdir(), "pixel-"));
  try {
    const out = path.join(dir, "diff.png");
    comparePng(solid(W, H, "#FFFFFF"), withBlock(W, H, 10, 10, "#FF6709"), { diffOut: out });
    assert.ok(existsSync(out));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("cli exits 0 on pass and 1 on fail", () => {
  const dir = mkdtempSync(path.join(tmpdir(), "pixel-"));
  try {
    const ref = path.join(dir, "ref.png");
    const same = path.join(dir, "same.png");
    const bad = path.join(dir, "bad.png");
    const diff = path.join(dir, "out.png");
    writeFileSync(ref, solid(W, H, "#FFFFFF"));
    writeFileSync(same, solid(W, H, "#FFFFFF"));
    writeFileSync(bad, withBlock(W, H, 50, 40, "#FF6709"));
    const cli = path.join(here, "compare.mjs");
    const ok = spawnSync(process.execPath, [cli, ref, same, "--diff", diff]);
    assert.equal(ok.status, 0);
    const fail = spawnSync(process.execPath, [cli, ref, bad, "--diff", diff]);
    assert.equal(fail.status, 1);
    assert.ok(existsSync(diff));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("cropRef returns the element at its board size", async () => {
  const png = await cropRef({
    surface: "admin",
    board: "SignIn",
    selector: "button",
    htmlRoot: fixtures,
  });
  assert.deepEqual(pngSize(png), { width: 200, height: 48 });
});

test("cropRef makes no network requests", async () => {
  let hits = 0;
  const server = createServer((_req, res) => {
    hits += 1;
    res.end("x");
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const dir = mkdtempSync(path.join(tmpdir(), "pixel-"));
  try {
    const { port } = server.address();
    mkdirSync(path.join(dir, "admin"));
    writeFileSync(
      path.join(dir, "admin", "Remote.html"),
      `<!doctype html><html><body style="margin:0;width:1440px"><div id="box" style="width:30px;height:30px"><img src="http://127.0.0.1:${port}/a.png"></div></body></html>`,
    );
    const png = await cropRef({ surface: "admin", board: "Remote", selector: "#box", htmlRoot: dir });
    assert.deepEqual(pngSize(png), { width: 30, height: 30 });
    assert.equal(hits, 0);
  } finally {
    server.close();
    rmSync(dir, { recursive: true, force: true });
  }
});

test("cropRef nth picks the nth match", async () => {
  const dir = mkdtempSync(path.join(tmpdir(), "pixel-"));
  try {
    mkdirSync(path.join(dir, "admin"));
    writeFileSync(
      path.join(dir, "admin", "Two.html"),
      `<!doctype html><html><body style="margin:0;width:1440px"><i style="display:block;width:10px;height:10px"></i><i style="display:block;width:20px;height:20px"></i></body></html>`,
    );
    const png = await cropRef({ surface: "admin", board: "Two", selector: "i", nth: 1, htmlRoot: dir });
    assert.deepEqual(pngSize(png), { width: 20, height: 20 });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
