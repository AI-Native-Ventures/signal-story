import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import test from "node:test";
import { DMG_SIZE, dmgBackgroundHtml } from "./generate-app-icons.mjs";

// A text guard cannot read a picture, so the installer art is pinned here. The
// hash changes whenever `node scripts/generate-app-icons.mjs` draws something
// different; update it together with a look at the new picture.
const DMG_BACKGROUND_SHA256 =
  "91b7b1f84c60f6b81d0f3f630ea1d30ee39164770135df2b944b5b1c95ad8d97";

const icons = new URL("../src-tauri/icons/", import.meta.url);

test("the Mac installer background is the committed Signal Story art", () => {
  const png = readFileSync(new URL("dmg-background.png", icons));
  assert.deepEqual(
    [...png.subarray(0, 8)],
    [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a],
  );
  assert.equal(png.readUInt32BE(16), DMG_SIZE.width);
  assert.equal(png.readUInt32BE(20), DMG_SIZE.height);
  assert.equal(
    createHash("sha256").update(png).digest("hex"),
    DMG_BACKGROUND_SHA256,
  );
});

test("the installer art is drawn at twice the window the Tauri config opens", () => {
  const config = JSON.parse(
    readFileSync(
      new URL("../src-tauri/tauri.conf.json", import.meta.url),
      "utf8",
    ),
  );
  const dmg = config.bundle.macOS.dmg;
  assert.equal(dmg.background, "icons/dmg-background.png");
  assert.equal(dmg.windowSize.width * 2, DMG_SIZE.width);
  assert.equal(dmg.windowSize.height * 2, DMG_SIZE.height);
  // The app and the Applications folder sit on the card's horizontal middle line.
  assert.equal(dmg.appPosition.y, dmg.applicationFolderPosition.y);
});

test("the installer art names the product and nothing older", () => {
  const html = dmgBackgroundHtml("");
  assert.match(html, /Signal Story/);
  assert.doesNotMatch(html, /colony|buzz/i);
  assert.match(html, /#F27B35/);
  assert.match(html, /#29ABE2/);
  assert.match(html, /#7AC943/);
});

test("no old brand source art stays in the icons folder", () => {
  assert.equal(existsSync(new URL("buzz-source.png", icons)), false);
  const names = readdirSync(icons, { recursive: true }).map(String);
  assert.deepEqual(
    names.filter((name) => /colony|buzz/i.test(name)),
    [],
  );
});
