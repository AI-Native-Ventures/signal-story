import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

// Static checks for coverage task C2 (content: breadcrumb, channel list, message row, divider, thumb, media card,
// crop target, the soft and outlined stat tiles and the notice's leading icon).

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const read = (...parts) => readFileSync(path.join(root, ...parts), "utf8");

const lists = ["Breadcrumb", "ChannelList", "MessageRow", "Divider"];
const surfaces = ["Thumb", "MediaCard", "CropTarget"];
const cssFiles = [
  ...lists.map((n) => ["src", "lists", `${n}.css`]),
  ...surfaces.map((n) => ["src", "surfaces", `${n}.css`]),
  ["src", "surfaces", "StatTile.css"],
  ["src", "surfaces", "Notice.css"],
  ["src", "buttons", "CardLink.css"],
  ["src", "buttons", "TextLink.css"],
];
const tsxFiles = [
  ...lists.map((n) => ["src", "lists", `${n}.tsx`]),
  ...surfaces.map((n) => ["src", "surfaces", `${n}.tsx`]),
];
const tokensCss = read("src", "tokens", "tokens.css");
const en = JSON.parse(readFileSync(path.join(root, "..", "i18n", "locales", "en.json"), "utf8"));
const strip = (text) => text.replace(/\/\*[\s\S]*?\*\//g, "");

test("C2 CSS has no raw hex colours, colour functions or px font sizes", () => {
  for (const parts of cssFiles) {
    const text = strip(read(...parts));
    assert.doesNotMatch(text, /#[0-9a-fA-F]{3,8}\b/, `${parts.join("/")} has a raw hex colour`);
    assert.doesNotMatch(text, /rgba?\(/, `${parts.join("/")} has a raw colour function`);
    assert.doesNotMatch(text, /font(-size)?\s*:[^;]*\d+(\.\d+)?px/, `${parts.join("/")} has a px font size`);
  }
});

test("C2 CSS is light only and reads only variables that exist", () => {
  for (const parts of cssFiles) {
    const text = read(...parts);
    assert.doesNotMatch(text, /prefers-color-scheme/, parts.join("/"));
    for (const m of text.matchAll(/var\((--ss-[a-z0-9-]+)/g)) {
      assert.ok(tokensCss.includes(`  ${m[1]}:`), `${parts.join("/")} reads ${m[1]}, which is not defined`);
    }
  }
});

test("every real :hover rule sits inside @media (hover: hover) and skips the selected row", () => {
  // The two button family files are older (Task 10) and keep their own hover rules; only the C2 files are checked here.
  for (const parts of cssFiles.filter((p) => p[1] !== "buttons")) {
    const text = strip(read(...parts));
    const outside = text.replace(/@media \(hover: hover\) \{(?:[^{}]|\{[^{}]*\})*\}/g, "");
    assert.doesNotMatch(outside, /:hover/, `${parts.join("/")} has a :hover rule outside the hover media query`);
  }
  const channel = strip(read("src", "lists", "ChannelList.css"));
  assert.match(channel, /\.ss-channel-item:hover:not\(\[data-selected="true"\]\)/);
  const media = strip(read("src", "surfaces", "MediaCard.css"));
  assert.match(media, /\[aria-pressed="false"\]:hover/, "the Select toggle does not change on hover once it is on");
});

test("no em-dashes in the C2 sources", () => {
  const files = [
    ...cssFiles,
    ...tsxFiles,
    ["gallery", "stories", "lists.coverage.tsx"],
    ["gallery", "stories", "surfaces.coverage.tsx"],
    ["test", "lists-content.spec.ts"],
    ["test", "surfaces-content.spec.ts"],
    ["test", "content.test.mjs"],
  ];
  for (const parts of files) assert.ok(!read(...parts).includes(String.fromCharCode(0x2014)), `${parts.join("/")} has an em-dash`);
});

test("components do not import CSS and keep literal text out of the markup", () => {
  for (const parts of tsxFiles) {
    const raw = read(...parts);
    assert.doesNotMatch(raw, /import\s+["'][^"']+\.css["']/, parts.join("/"));
    const text = strip(raw).replace(/\/\/.*$/gm, "");
    assert.doesNotMatch(text, />\s*[A-Za-z][^<>{}=;]*[A-Za-z]\s*</, `${parts.join("/")} has literal text between tags`);
  }
});

test("every string the C2 components draw themselves is in the catalogue", () => {
  assert.equal(en.lists.breadcrumb.label, "Breadcrumb");
  assert.equal(typeof en.lists.breadcrumb.separator, "string");
  assert.equal(en.lists.channels.label, "Channels");
  assert.equal(en.lists.channels.withCount, "{label}, {count}");
  assert.equal(en.lists.message.list, "Messages");
  assert.equal(en.lists.message.replyOne, "{count} reply");
  assert.equal(en.lists.message.replyMany, "{count} replies");
  for (const key of ["select", "selected", "details"]) assert.equal(typeof en.surfaces.media[key], "string", key);
  // Every literal key the components pass to t() is a string in the catalogue.
  for (const parts of tsxFiles) {
    for (const m of read(...parts).matchAll(/\bt\(\s*"([A-Za-z0-9_.]+)"/g)) {
      let node = en;
      for (const part of m[1].split(".")) node = node?.[part];
      assert.equal(typeof node, "string", `${parts.join("/")}: t("${m[1]}") is not in en.json`);
    }
  }
});

test("the new sizes come from tokens, not from component CSS", () => {
  const layout = [
    "--ss-layout-admin-channel-row-height",
    "--ss-layout-admin-channel-agent-row-height",
    "--ss-layout-admin-channel-summary-height",
    "--ss-layout-admin-media-card-photo-height",
    "--ss-layout-admin-media-card-select-height",
    "--ss-layout-admin-crop-tile",
    "--ss-layout-admin-crop-circle",
    "--ss-layout-phone-thumb-small-width",
    "--ss-layout-phone-thumb-small-height",
    "--ss-layout-phone-thumb-large-width",
    "--ss-layout-phone-thumb-large-height",
  ];
  for (const name of layout) assert.ok(tokensCss.includes(`  ${name}:`), name);
  // The media card photo is the corrected 118 (board batch 2 moves admin/Industry from 130).
  assert.match(tokensCss, /--ss-layout-admin-media-card-photo-height: 7\.375rem;/);
});

test("the breadcrumb reuses TextLink, the link card reuses CardLink, the message footer reuses Badge and TextLink", () => {
  assert.match(read("src", "lists", "Breadcrumb.tsx"), /<TextLink[^>]*tone="muted"[^>]*inheritText/);
  assert.match(read("src", "surfaces", "MediaCard.tsx"), /<CardLink[^>]*media/);
  assert.match(read("src", "surfaces", "MediaCard.tsx"), /<Button size="admin-36" variant="quiet"/);
  const message = read("src", "lists", "MessageRow.tsx");
  assert.match(message, /<TextLink href=/);
  assert.match(message, /<Badge tone="neutral">/);
  const channel = read("src", "lists", "ChannelList.tsx");
  for (const used of ["<Count ", "<Badge tone=\"danger\">", "<AgentPortrait", "<Dot ", "<Avatar"]) assert.ok(channel.includes(used), used);
});
