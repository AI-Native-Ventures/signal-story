import assert from "node:assert/strict";
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "node:test";
import { comparePng } from "./compare.mjs";
import { solid, withBlock } from "./png-helpers.mjs";
import { captureProof, clearProofDir, familyOf, proofDirFromEnv, writeStoryIndex } from "./proof-capture.mjs";

const story = { id: "buttons-variant-primary", ref: { board: "Leads", nth: 2 } };

function tmp() {
  return mkdtempSync(path.join(tmpdir(), "proof-"));
}

test("familyOf is the first segment of the id", () => {
  assert.equal(familyOf("buttons-variant-primary"), "buttons");
  assert.equal(familyOf("icon"), "icon");
});

test("proofDirFromEnv is undefined when the variable is unset or empty", () => {
  assert.equal(proofDirFromEnv({}), undefined);
  assert.equal(proofDirFromEnv({ SS_PROOF_DIR: "" }), undefined);
  assert.equal(proofDirFromEnv({ SS_PROOF_DIR: "/x/y" }), "/x/y");
});

test("a same-size comparison writes ref, actual and diff, and one results line", () => {
  const work = tmp();
  const dir = path.join(work, "proof");
  try {
    const ref = solid(20, 10, "#FFFFFF");
    const actual = withBlock(20, 10, 10, 10, "#000000");
    const diffOut = path.join(work, "diff.png");
    const result = comparePng(ref, actual, { diffOut });
    const line = captureProof({ dir, story, refPng: ref, actualPng: actual, result, diffPath: diffOut, ink: 1.5, inkPass: false });
    assert.deepEqual(readdirSync(dir).sort(), [
      "buttons-variant-primary.actual.png",
      "buttons-variant-primary.diff.png",
      "buttons-variant-primary.ref.png",
      "results.jsonl",
    ]);
    const rows = readFileSync(path.join(dir, "results.jsonl"), "utf8").trim().split("\n").map((l) => JSON.parse(l));
    assert.equal(rows.length, 1);
    assert.deepEqual(rows[0], line);
    assert.equal(line.id, "buttons-variant-primary");
    assert.equal(line.family, "buttons");
    assert.equal(line.board, "Leads");
    assert.equal(line.nth, 2);
    assert.equal(line.ratio, result.ratio);
    assert.equal(line.diffPixels, result.diffPixels);
    assert.equal(line.ink, 1.5);
    assert.equal(line.width, 20);
    assert.equal(line.height, 10);
    assert.equal(line.pixelPass, false);
    assert.equal(line.pass, false);
    assert.equal(readFileSync(path.join(dir, "buttons-variant-primary.diff.png")).equals(readFileSync(diffOut)), true);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
});

test("a pass is captured too, and a failing ink check alone makes pass false", () => {
  const work = tmp();
  try {
    const png = solid(8, 8, "#FFFFFF");
    const diffOut = path.join(work, "diff.png");
    const result = comparePng(png, png, { diffOut });
    const ok = captureProof({ dir: work, story, refPng: png, actualPng: png, result, diffPath: diffOut, ink: 1, inkPass: true });
    assert.equal(ok.pass, true);
    const inkFail = captureProof({ dir: work, story: { id: "fields-x" }, refPng: png, actualPng: png, result, diffPath: diffOut, ink: 1.2, inkPass: false });
    assert.equal(inkFail.pixelPass, true);
    assert.equal(inkFail.pass, false);
    assert.equal(inkFail.board, null);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
});

test("a size mismatch keeps both crops, has no diff image and records both sizes", () => {
  const work = tmp();
  try {
    const ref = solid(20, 10, "#FFFFFF");
    const actual = solid(24, 10, "#FFFFFF");
    const result = comparePng(ref, actual, { diffOut: path.join(work, "never.png") });
    const line = captureProof({ dir: work, story, refPng: ref, actualPng: actual, result, diffPath: path.join(work, "never.png") });
    assert.equal(line.reason, "size");
    assert.equal(line.actualWidth, 24);
    assert.equal(line.pass, false);
    assert.equal(existsSync(path.join(work, "buttons-variant-primary.diff.png")), false);
    assert.equal(existsSync(path.join(work, "buttons-variant-primary.ref.png")), true);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
});

test("with no proof dir nothing is written and nothing is returned", () => {
  const work = tmp();
  try {
    const png = solid(8, 8, "#FFFFFF");
    const result = comparePng(png, png);
    assert.equal(captureProof({ dir: undefined, story, refPng: png, actualPng: png, result }), null);
    assert.equal(writeStoryIndex(undefined, [{ id: "a-b", surface: "admin", width: 1 }]), false);
    assert.deepEqual(readdirSync(work), []);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
});

test("writeStoryIndex lists every story with its family and whether it has a ref", () => {
  const work = tmp();
  try {
    writeStoryIndex(work, [
      { id: "lists-a", surface: "admin", width: 100, ref: { board: "B", nth: 1 } },
      { id: "icon-b", surface: "phone", width: 24 },
    ]);
    const rows = JSON.parse(readFileSync(path.join(work, "stories.json"), "utf8"));
    assert.deepEqual(rows.map((r) => [r.id, r.family, r.hasRef, r.nth]), [
      ["lists-a", "lists", true, 1],
      ["icon-b", "icon", false, 0],
    ]);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
});

test("clearProofDir removes the capture files and leaves anything else alone", () => {
  const work = tmp();
  try {
    for (const name of ["a.ref.png", "a.actual.png", "a.diff.png", "results.jsonl", "tests.jsonl", "stories.json", "notes.txt", "keep.png"]) {
      writeFileSync(path.join(work, name), "x");
    }
    clearProofDir(work);
    assert.deepEqual(readdirSync(work).sort(), ["keep.png", "notes.txt"]);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
});
