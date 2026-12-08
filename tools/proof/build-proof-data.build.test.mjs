// The builder end to end on a tiny synthetic proof dir, with --skip-shots (no gallery, no Vite). It does start Chromium
// for the composites, which takes about a second. screenshotFamily and the gallery view are NOT covered here (they need
// the Vite server); the full capture run is what exercises them.
import assert from "node:assert/strict";
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "node:test";
import { comparePng } from "../pixel/compare.mjs";
import { solid, withBlock } from "../pixel/png-helpers.mjs";
import { captureProof, writeStoryIndex } from "../pixel/proof-capture.mjs";
import { build, parseArgs } from "./build-proof-data.mjs";

test("parseArgs reads the options and refuses a missing dir or an unknown flag", () => {
  assert.deepEqual(parseArgs(["--in", "a", "--out", "b"]), { maxFileMb: 12, skipShots: false, in: "a", out: "b" });
  const full = parseArgs(["--in", "a", "--out", "b", "--skip-shots", "--gallery-url", "http://x", "--max-file-mb", "3"]);
  assert.equal(full.skipShots, true);
  assert.equal(full.galleryUrl, "http://x");
  assert.equal(full.maxFileMb, 3);
  assert.throws(() => parseArgs(["--in", "a"]), /usage/);
  assert.throws(() => parseArgs(["--out", "b"]), /usage/);
  assert.throws(() => parseArgs(["--in", "a", "--out", "b", "--bogus"]), /unknown argument --bogus/);
});

/** Width and height of a WebP data URI (lossy VP8 or extended VP8X), read from the header. */
function webpSize(dataUri) {
  assert.match(dataUri, /^data:image\/webp;base64,/);
  const b = Buffer.from(dataUri.split(",")[1], "base64");
  assert.equal(b.toString("ascii", 0, 4), "RIFF");
  assert.equal(b.toString("ascii", 8, 12), "WEBP");
  const kind = b.toString("ascii", 12, 16);
  if (kind === "VP8X") return { w: 1 + b.readUIntLE(24, 3), h: 1 + b.readUIntLE(27, 3) };
  if (kind === "VP8 ") return { w: b.readUInt16LE(26) & 0x3fff, h: b.readUInt16LE(28) & 0x3fff };
  if (kind === "VP8L") {
    const bits = b.readUInt32LE(21);
    return { w: (bits & 0x3fff) + 1, h: ((bits >> 14) & 0x3fff) + 1 };
  }
  throw new Error(`unexpected webp chunk ${kind}`);
}

/** A capture dir as the harness leaves it: one pass, one pixel failure, one size mismatch, one story with no ref. */
function syntheticRaw(dir) {
  const stories = [
    { id: "fields-pass", surface: "admin", width: 20, ref: { board: "Leads", nth: 1 } },
    { id: "fields-px", surface: "admin", width: 20, ref: { board: "Leads" } },
    { id: "buttons-size", surface: "phone", width: 20, ref: { board: "Home" } },
    { id: "buttons-noref", surface: "phone", width: 20 },
  ];
  writeStoryIndex(dir, stories);
  const white = solid(20, 10, "#FFFFFF");
  const cases = [
    ["fields-pass", white, white],
    ["fields-px", white, withBlock(20, 10, 10, 10, "#000000")],
    ["buttons-size", white, solid(24, 10, "#FFFFFF")],
  ];
  for (const [id, ref, actual] of cases) {
    const diffPath = path.join(dir, `.${id}.tmp-diff.png`);
    const result = comparePng(ref, actual, { diffOut: diffPath });
    captureProof({ dir, story: stories.find((s) => s.id === id), refPng: ref, actualPng: actual, result, diffPath, ink: 1, inkPass: true });
    rmSync(diffPath, { force: true });
  }
  const tests = [
    { title: "matches board: fields-pass", file: "visual.spec.ts", status: "passed" },
    { title: "matches board: fields-px", file: "visual.spec.ts", status: "failed" },
    { title: "matches board: buttons-size", file: "visual.spec.ts", status: "failed" },
    { title: "Enter activates: buttons-a", file: "buttons.spec.ts", status: "passed" },
    { title: "disabled does nothing", file: "buttons.spec.ts", status: "failed" },
    { title: "month tiles", file: "controls.spec.ts", status: "passed" },
  ];
  writeFileSync(path.join(dir, "tests.jsonl"), `${tests.map((t) => JSON.stringify(t)).join("\n")}\n`);
}

const json = (...parts) => JSON.parse(readFileSync(path.join(...parts), "utf8"));

test("build turns a proof dir into summary.json and one composite data file per family", async () => {
  const work = mkdtempSync(path.join(tmpdir(), "proofbuild-"));
  const raw = path.join(work, "raw");
  const out = path.join(work, "out");
  try {
    syntheticRaw(raw);
    const listing = await build({ in: raw, out, skipShots: true, maxFileMb: 12 });
    assert.deepEqual(
      listing.map((f) => f.file),
      ["data/buttons.json", "data/fields.json", "shots/index.json", "summary.json"],
    );

    const summary = json(out, "summary.json");
    assert.equal(summary.totals.stories, 4);
    assert.equal(summary.totals.withRef, 3);
    assert.equal(summary.totals.captured, 3);
    assert.equal(summary.totals.passing, 1);
    assert.equal(summary.totals.failing, 2);
    assert.equal(summary.totals.maxRatio, 1);
    assert.deepEqual(summary.totals.visualTests, { passed: 1, failed: 2, skipped: 0, total: 3 });
    assert.deepEqual(summary.totals.interactiveTests, { passed: 2, failed: 1, skipped: 0, total: 3 });
    assert.equal(summary.families.fields.passing, 1);
    assert.equal(summary.families.fields.failing, 1);
    assert.equal(summary.families.buttons.stories, 2);
    assert.equal(summary.families.buttons.withRef, 1);
    assert.deepEqual(summary.families.buttons.interactive, { passed: 1, failed: 1, skipped: 0, total: 2 });
    assert.deepEqual(summary.families.fields.dataFiles, ["data/fields.json"]);
    assert.deepEqual(summary.families.controls.dataFiles, []);
    assert.deepEqual(summary.worst10.map((w) => w.id), ["buttons-size", "fields-px", "fields-pass"]);
    assert.equal(summary.worst10[0].reason, "size");
    assert.deepEqual(json(out, "shots", "index.json"), []);

    const fields = json(out, "data", "fields.json");
    assert.deepEqual(fields.map((i) => [i.id, i.pass, i.board, i.nth, i.w, i.h]), [
      ["fields-pass", true, "Leads", 1, 20, 10],
      ["fields-px", false, "Leads", 0, 20, 10],
    ]);
    // board | render | diff with two 8 px gutters
    assert.deepEqual(webpSize(fields[0].img), { w: 20 + 20 + 20 + 16, h: 10 });
    const buttons = json(out, "data", "buttons.json");
    assert.equal(buttons.length, 1);
    assert.equal(buttons[0].pass, false);
    assert.equal(buttons[0].ratio, 1);
    // a size mismatch has no diff image: the third panel is as wide as the wider of the two
    assert.deepEqual(webpSize(buttons[0].img), { w: 20 + 24 + 24 + 16, h: 10 });
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
});

test("build splits a family into data/<family>-2.json when a file would pass the limit, and loses no item", async () => {
  const work = mkdtempSync(path.join(tmpdir(), "proofbuild-"));
  const raw = path.join(work, "raw");
  const out = path.join(work, "out");
  try {
    syntheticRaw(raw);
    // 0.0001 MB is about 100 bytes: every composite is bigger, so each item gets a file of its own.
    await build({ in: raw, out, skipShots: true, maxFileMb: 0.0001 });
    assert.deepEqual(readdirSync(path.join(out, "data")).sort(), ["buttons.json", "fields-2.json", "fields.json"]);
    const ids = ["fields.json", "fields-2.json"].flatMap((f) => json(out, "data", f).map((i) => i.id));
    assert.deepEqual(ids, ["fields-pass", "fields-px"]);
    assert.deepEqual(json(out, "summary.json").families.fields.dataFiles, ["data/fields.json", "data/fields-2.json"]);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
});

test("build rebuilds from scratch: files of an earlier build are gone, and an empty capture is an error", async () => {
  const work = mkdtempSync(path.join(tmpdir(), "proofbuild-"));
  const raw = path.join(work, "raw");
  const out = path.join(work, "out");
  try {
    syntheticRaw(raw);
    await build({ in: raw, out, skipShots: true, maxFileMb: 0.0001 });
    assert.equal(existsSync(path.join(out, "data", "fields-2.json")), true);
    await build({ in: raw, out, skipShots: true, maxFileMb: 12 });
    assert.equal(existsSync(path.join(out, "data", "fields-2.json")), false);
    const empty = path.join(work, "empty");
    await assert.rejects(() => build({ in: empty, out, skipShots: true, maxFileMb: 12 }), /no comparisons/);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
});
