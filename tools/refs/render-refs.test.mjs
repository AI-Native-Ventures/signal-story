import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";
import { checkManifest } from "./check-manifest.mjs";
import { renderRefs } from "./render-refs.mjs";
import { unwrapBoards } from "./unwrap-boards.mjs";

const here = fileURLToPath(new URL(".", import.meta.url));
const FIXTURE_CANVASES = join(here, "fixtures", "canvases");
const FIXTURE_HTML = join(here, "fixtures", "html");
const FIXTURE_MANIFEST = join(here, "fixtures", "manifest.json");
const CHECK_CLI = join(here, "check-manifest.mjs");

const scratch = [];
function tmp(label) {
  const dir = mkdtempSync(join(tmpdir(), `refs-${label}-`));
  scratch.push(dir);
  return dir;
}
after(() => {
  for (const dir of scratch) rmSync(dir, { recursive: true, force: true });
});

const byName = (list, name) => list.find((x) => `${x.surface}/${x.board}` === name);
const size = (r) => [r.width, r.height];

// The stored DM Sans files, as a file: url (the render requires DM Sans to be declared and loaded).
const STORED_FONT_CSS = `<style>${[400, 500, 600, 700]
  .map(
    (w) =>
      `@font-face{font-family:"DM Sans";font-weight:${w};src:url(${new URL(
        `../../packages/ui/assets/fonts/dm-sans-latin-${w}-normal.woff2`,
        import.meta.url,
      ).href}) format("woff2")}`,
  )
  .join("")}</style>`;

// A one-board html dir for renders of hand-made pages.
function writeBoard(html, name = "admin/Probe", dims = "1440x720") {
  const root = tmp("board");
  const file = join(root, `${name}.html`);
  mkdirSync(join(file, ".."), { recursive: true });
  writeFileSync(
    file,
    `<!doctype html><html><head><meta charset="utf-8"><meta name="board-size" content="${dims}">${STORED_FONT_CSS}</head><body style="margin:0">${html}</body></html>`,
  );
  return root;
}

test("unwrapped html has no script and no external requests", async () => {
  const out = tmp("unwrap");
  const m = await unwrapBoards({ canvases: FIXTURE_CANVASES, out, only: ["admin/SignIn"] });
  assert.equal(m.boards.length, 1);
  const html = readFileSync(join(out, "html/admin/SignIn.html"), "utf8");
  assert.doesNotMatch(html, /<script/i);
  assert.doesNotMatch(html, /fonts\.googleapis/);
  assert.doesNotMatch(html, /\/_blob\//);
  assert.match(html, /@font-face/);
  const [r] = await renderRefs({ html: join(out, "html"), out: join(out, "png"), only: ["admin/SignIn"] });
  assert.equal(r.externalRequests.length, 0);
});

test("blob urls are rewritten through blob-map.json", async () => {
  const out = tmp("blobs");
  await unwrapBoards({ canvases: FIXTURE_CANVASES, out, only: ["client/Main"] });
  const html = readFileSync(join(out, "html/client/Main.html"), "utf8");
  assert.doesNotMatch(html, /\/_blob\//);
  assert.match(html, /ui-refs\/fixtures\/images\/sample-site-kasi-coals\.webp/);
  // The rewritten image path must resolve: the render fails on any broken asset.
  const [r] = await renderRefs({ html: join(out, "html"), out: join(out, "png"), only: ["client/Main"] });
  assert.equal(r.externalRequests.length, 0);
});

test("unwrap rejects a blob id that is not in blob-map.json", async () => {
  const canvases = tmp("badblob");
  mkdirSync(join(canvases, "admin"));
  writeFileSync(join(canvases, "admin/canvas.json"), JSON.stringify({ boards: { "Bad.dc.html": { w: 1440, h: 720 } } }));
  writeFileSync(
    join(canvases, "admin/Bad.dc.html"),
    `<x-dc><helmet><style>.a{background-image:url(/_blob/${"f".repeat(32)})}</style></helmet><div class="a">x</div></x-dc>`,
  );
  await assert.rejects(unwrapBoards({ canvases, out: tmp("badblob-out") }), /unknown blob/);
});

test("unwrap rejects a script inside the board markup", async () => {
  const canvases = tmp("script");
  mkdirSync(join(canvases, "admin"));
  writeFileSync(join(canvases, "admin/canvas.json"), JSON.stringify({ boards: { "Bad.dc.html": { w: 1440, h: 720 } } }));
  writeFileSync(join(canvases, "admin/Bad.dc.html"), "<x-dc><helmet></helmet><div>x</div><script>alert(1)</script></x-dc>");
  await assert.rejects(unwrapBoards({ canvases, out: tmp("script-out") }), /script/);
});

test("committed fixture html is in sync with the fixture canvases", async () => {
  const out = tmp("sync");
  await unwrapBoards({ canvases: FIXTURE_CANVASES, out });
  // Asset paths are relative to the output dir, so compare with the prefix normalised.
  const norm = (s) => s.replace(/(?:\.\.\/)+(?:[^"')]*?\/)?(?=packages\/ui\/assets\/|ui-refs\/fixtures\/)/g, "@/");
  for (const name of ["admin/SignIn", "client/Main", "client/Start"]) {
    assert.equal(
      norm(readFileSync(join(out, `html/${name}.html`), "utf8")),
      norm(readFileSync(join(FIXTURE_HTML, `${name}.html`), "utf8")),
      `${name} fixture is stale: run tools/refs/unwrap-boards.mjs on the fixture canvases`,
    );
  }
});

test("render is deterministic on one machine", async () => {
  const [a] = await renderRefs({ html: FIXTURE_HTML, out: tmp("a"), only: ["admin/SignIn"] });
  const [b] = await renderRefs({ html: FIXTURE_HTML, out: tmp("b"), only: ["admin/SignIn"] });
  assert.equal(a.pngSha256, b.pngSha256);
  assert.ok(existsSync(a.pngPath));
});

test("admin is 1440 wide, phone is 390 x 844", async () => {
  const r = await renderRefs({ html: FIXTURE_HTML, out: tmp("size"), only: ["admin/SignIn", "client/Start"] });
  assert.equal(byName(r, "admin/SignIn").width, 1440);
  assert.deepEqual(size(byName(r, "client/Start")), [390, 844]);
});

test("a render draws the board, not a blank page", async () => {
  const blank = writeBoard("", "client/Blank", "390x844");
  const [empty] = await renderRefs({ html: blank, out: tmp("blank"), only: ["client/Blank"] });
  const [start] = await renderRefs({ html: FIXTURE_HTML, out: tmp("start"), only: ["client/Start"] });
  assert.notEqual(empty.pngSha256, start.pngSha256);
});

test("fails when DM Sans is not loaded", async () => {
  const emptyDir = tmp("nofonts");
  await assert.rejects(
    renderRefs({ html: FIXTURE_HTML, out: tmp("nofont-out"), only: ["admin/SignIn"], fontsDir: emptyDir }),
    /font not loaded/,
  );
});

test("stored fonts are used: the render differs from a fallback-font render", async () => {
  const probe = (family) => `<p style="font: 400 40px ${family}; margin: 20px">Handgloves quickly 0123</p>`;
  const withFont = writeBoard(probe("'DM Sans', serif"), "admin/Probe", "800x200");
  const without = writeBoard(probe("serif"), "admin/Probe", "800x200");
  const [a] = await renderRefs({ html: withFont, out: tmp("pa"), only: ["admin/Probe"] });
  const [b] = await renderRefs({ html: without, out: tmp("pb"), only: ["admin/Probe"] });
  assert.notEqual(a.pngSha256, b.pngSha256);
});

test("an external request is blocked and reported", async () => {
  const html = writeBoard('<img src="https://example.invalid/x.png" alt="">');
  const [r] = await renderRefs({ html, out: tmp("ext"), only: ["admin/Probe"] });
  assert.deepEqual(r.externalRequests, ["https://example.invalid/x.png"]);
});

test("fails when a local image does not load", async () => {
  const html = writeBoard('<img src="./missing.png" alt="" width="40" height="40">');
  await assert.rejects(renderRefs({ html, out: tmp("img"), only: ["admin/Probe"] }), /asset not loaded/);
});

test("renderRefs rejects an unknown board name", async () => {
  await assert.rejects(
    renderRefs({ html: FIXTURE_HTML, out: tmp("unknown"), only: ["admin/Nope"] }),
    /board not found: admin\/Nope/,
  );
});

test("WhatsApp mimics and journey are reference only", async () => {
  const m = await unwrapBoards({ canvases: FIXTURE_CANVASES, out: tmp("ref"), only: ["client/Main", "client/Start"] });
  assert.equal(byName(m.boards, "client/Main").referenceOnly, true);
  assert.equal(byName(m.boards, "client/Start").referenceOnly, false);
  assert.deepEqual(size(byName(m.boards, "client/Start")), [390, 844]);
});

test("manifest stores the sha256 of each board html", async () => {
  const out = tmp("manifest");
  await unwrapBoards({ canvases: FIXTURE_CANVASES, out });
  const manifest = JSON.parse(readFileSync(join(out, "manifest.json"), "utf8"));
  assert.equal(manifest.boards.length, 3);
  assert.deepEqual(checkManifest({ manifest: join(out, "manifest.json") }), []);
});

test("check-manifest passes on the committed fixtures", () => {
  assert.deepEqual(checkManifest({ manifest: FIXTURE_MANIFEST }), []);
  const run = spawnSync(process.execPath, [CHECK_CLI, "--manifest", FIXTURE_MANIFEST], { encoding: "utf8" });
  assert.equal(run.status, 0, run.stderr);
});

test("check-manifest fails on a tampered copy", () => {
  const copy = tmp("tamper");
  cpSync(FIXTURE_HTML, join(copy, "html"), { recursive: true });
  cpSync(FIXTURE_MANIFEST, join(copy, "manifest.json"));
  assert.deepEqual(checkManifest({ manifest: join(copy, "manifest.json") }), []);

  const file = join(copy, "html/admin/SignIn.html");
  writeFileSync(file, `${readFileSync(file, "utf8")}<!-- edited -->`);

  assert.deepEqual(checkManifest({ manifest: join(copy, "manifest.json") }), ["admin/SignIn"]);
  const run = spawnSync(process.execPath, [CHECK_CLI, "--manifest", join(copy, "manifest.json")], { encoding: "utf8" });
  assert.equal(run.status, 1);
  assert.match(run.stderr, /refs out of date: admin\/SignIn/);
});

test("check-manifest fails on a board html that is not in the manifest, or missing", () => {
  const copy = tmp("extra");
  cpSync(FIXTURE_HTML, join(copy, "html"), { recursive: true });
  cpSync(FIXTURE_MANIFEST, join(copy, "manifest.json"));
  writeFileSync(join(copy, "html/client/Added.html"), "<!doctype html>");
  rmSync(join(copy, "html/client/Main.html"));
  assert.deepEqual(checkManifest({ manifest: join(copy, "manifest.json") }).sort(), ["client/Added", "client/Main"]);
});
