// Outreach screen: the words and numbers the brief pins (today_panel, number_rows, bucket_counts, paused_state).
// The board itself is checked pixel for pixel by `pnpm -C desktop test:screens --grep Outreach`; this renders the screen
// to markup, so the paused state (which no board draws) is covered too.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { OutreachScreen } from "./Outreach.tsx";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixture = JSON.parse(
  readFileSync(
    path.resolve(here, "../../../../ui-refs/fixtures/admin/Outreach.json"),
    "utf8",
  ),
);

const text = (html) =>
  html
    .replace(/<[^>]*>/g, " ")
    .replace(/&#x27;/g, "'")
    .replace(/\s+/g, " ")
    .trim();
const render = (vm, props = {}) =>
  text(renderToStaticMarkup(createElement(OutreachScreen, { vm, ...props })));

test("today_panel: 30 of 60 offers sent, 14 replied, 4 said Build it, 13%, 2 said no thanks", () => {
  const out = render(fixture);
  assert.match(out, /Today 30 of 60 offers sent/);
  assert.match(out, /14 replied/);
  assert.match(out, /4 said Build it/);
  assert.match(out, /13% of offers say Build it/);
  assert.match(out, /2 said no thanks/);
});

test("number_rows: each sending number shows its cap state and its count", () => {
  const out = render(fixture);
  assert.match(out, /Number 1 Signal Story Cap reached/);
  assert.match(out, /30 of 30 today/);
  assert.match(out, /Number 2 Horizon Labs Starts 08:00/);
  assert.match(out, /0 of 30 today/);
});

test("bucket_counts: 32, 26, 10, 4, 14, 3 with the hidden rest as 'N more'", () => {
  const out = render(fixture);
  const counts = [
    ["Next to send", 32, "29 more"],
    ["Offer sent", 26, "23 more"],
    ["Replied", 10, "8 more"],
    ["Said Build it", 4, "2 more"],
    ["Ignored 72 hours", 14, "12 more"],
    ["No thanks", 3, undefined],
  ];
  for (const [title, count, more] of counts) {
    assert.ok(out.includes(`${title} ${count}`), `${title} ${count}`);
    if (more) assert.ok(out.includes(more), more);
  }
  // No thanks shows all three cards, so it has no tail.
  assert.equal(/\b(3|0) more/.test(out), false);
});

test("paused_state: Pause sending becomes Resume sending and a notice says sending is paused", () => {
  const live = render(fixture);
  assert.match(live, /Pause sending/);
  assert.doesNotMatch(live, /Resume sending/);
  assert.doesNotMatch(live, /Sending is paused/);
  const paused = render({ ...fixture, paused: true });
  assert.match(paused, /Resume sending/);
  assert.doesNotMatch(paused, /Pause sending/);
  assert.match(
    paused,
    /Sending is paused\. Nothing goes out until you resume\./,
  );
});

test("the screen has no em-dash in what it shows", () => {
  assert.equal(render({ ...fixture, paused: true }).includes("\u2014"), false);
});
