import assert from "node:assert/strict";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { pngSize, solid } from "../../../tools/pixel/png-helpers.mjs";
import { compareStory, cropArgs } from "./helpers.ts";

const here = path.dirname(fileURLToPath(import.meta.url));
const read = (...parts) => readFileSync(path.join(here, "..", ...parts), "utf8");

const board = { surface: "admin", board: "Leads", selector: "label" };

test("cropArgs turns the pinWidth flag into the story's width", () => {
  const args = cropArgs({ id: "s", width: 900, ref: { ...board, pinWidth: true } });
  assert.deepEqual(args, { ...board, pinWidth: 900 });
});

test("cropArgs leaves pinWidth unset when the ref does not ask for it", () => {
  const args = cropArgs({ id: "s", width: 900, ref: board });
  assert.equal(args.pinWidth, undefined);
  assert.equal(args.board, "Leads");
});

test("cropArgs fails for a story without a ref", () => {
  assert.throws(() => cropArgs({ id: "no-ref", width: 10 }), /no-ref has no ref/);
});

test("a size mismatch saves both crops and names both sizes in the failure message", () => {
  const dir = mkdtempSync(path.join(tmpdir(), "visual-"));
  try {
    const ref = solid(900, 51, "#FFFFFF");
    const actual = solid(905, 51, "#FFFFFF");
    const { result, message } = compareStory("fields-admin-search-leads", ref, actual, dir);
    assert.equal(result.pass, false);
    assert.equal(result.reason, "size");
    assert.match(message, /ref 900x51/);
    assert.match(message, /actual 905x51/);
    assert.deepEqual(pngSize(readFileSync(path.join(dir, "fields-admin-search-leads.ref.png"))), { width: 900, height: 51 });
    assert.deepEqual(pngSize(readFileSync(path.join(dir, "fields-admin-search-leads.actual.png"))), { width: 905, height: 51 });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("a pass saves no crops and has no message", () => {
  const dir = mkdtempSync(path.join(tmpdir(), "visual-"));
  try {
    const png = solid(20, 20, "#FFFFFF");
    const { result, message } = compareStory("fields-pass", png, png, dir);
    assert.equal(result.pass, true);
    assert.equal(message, "");
    assert.equal(existsSync(path.join(dir, "fields-pass.ref.png")), false);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("the visual spec builds its crop arguments and failure message through these helpers", () => {
  const spec = read("test", "visual.spec.ts");
  assert.match(spec, /cropRef\(\{ \.\.\.cropArgs\(story\), browser \}\)/);
  assert.match(spec, /compareStory\(story\.id, refPng, actual\)/);
  assert.match(spec, /expect\(result, message\)/);
});

test("the Leads search story has its board ref again, pinned to the story width", () => {
  const stories = read("gallery", "stories", "fields.stories.tsx");
  const leads = stories.slice(stories.indexOf('id: "fields-admin-search-leads"'));
  const block = leads.slice(0, leads.indexOf('id: "fields-admin-search-page"'));
  assert.match(block, /board: "Leads"/);
  assert.match(block, /pinWidth: true/);
  assert.match(block, /width: 900,/);
});
