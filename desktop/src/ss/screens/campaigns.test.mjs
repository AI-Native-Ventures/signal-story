// P2-T03: behaviour of the New campaign and All campaigns screens (the pixel and copy check is `pnpm test:screens`).
// Rendered to static markup with the real screens, so the checks bind the production components, not a copy of the logic.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { CampaignsScreen } from "./Campaigns.tsx";
import { filterCampaigns, statusCounts } from "./Campaigns.vm.ts";
import { NewCampaignScreen } from "./NewCampaign.tsx";
import {
  canApprove,
  formatRand,
  parseRandToCents,
  parseTarget,
} from "./NewCampaign.vm.ts";

const fixtures = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../../../../ui-refs/fixtures/admin",
);
const load = (name) =>
  JSON.parse(readFileSync(path.join(fixtures, `${name}.json`), "utf8"));

const draft = (over = {}) => ({
  name: "Upholstery",
  typeIds: ["furniture-upholstery"],
  location: "Soweto",
  target: 500,
  fitNote: "",
  budgetCents: 40000,
  budgetApproved: true,
  ...over,
});

/** The opening tag of the first button whose text is `label`. */
function buttonTag(html, label) {
  const m = new RegExp(`<button[^>]*>(?:(?!</button>).)*${label}`).exec(html);
  assert.ok(m, `no button "${label}" in the markup`);
  return m[0];
}

test("approve_gate: the gate is open only when ticked, with a target and a budget", () => {
  assert.equal(canApprove(draft()), true);
  assert.equal(canApprove(draft({ budgetApproved: false })), false);
  assert.equal(canApprove(draft({ target: null })), false);
  assert.equal(canApprove(draft({ target: 0 })), false);
  assert.equal(canApprove(draft({ budgetCents: null })), false);
  assert.equal(canApprove(draft({ budgetCents: 0 })), false);
});

test("approve_gate: Approve and start is disabled until the budget is approved, and while target or budget is empty", () => {
  const vm = load("NewCampaign");
  const render = (over) =>
    renderToStaticMarkup(
      createElement(NewCampaignScreen, { vm: { ...vm, ...over } }),
    );
  const disabled = (html) =>
    /aria-disabled="true"/.test(buttonTag(html, "Approve and start"));
  assert.equal(disabled(render({})), false, "ticked, target and budget set");
  assert.equal(disabled(render({ budgetApproved: false })), true, "not ticked");
  assert.equal(disabled(render({ target: null })), true, "no target");
  assert.equal(disabled(render({ budgetCents: null })), true, "no budget");
  assert.match(
    render({}),
    /role="checkbox"[^>]*aria-checked="true"/,
    "the approval box is a ticked checkbox",
  );
  assert.match(render({}), /I approve this campaign&#x27;s maximum budget\./);
});

test("approve_gate: the budget is read and shown in rand", () => {
  assert.equal(formatRand(40000), "R400");
  assert.equal(formatRand(null), "");
  assert.equal(parseRandToCents("R400"), 40000);
  assert.equal(parseRandToCents("400"), 40000);
  assert.equal(parseRandToCents("R1 250.50"), 125050);
  assert.equal(parseRandToCents(""), null);
  assert.equal(parseRandToCents("abc"), null);
  assert.equal(parseRandToCents("R90071992547409910"), null, "past 2^53 cents");
  assert.equal(parseRandToCents("R90071992547409"), 9007199254740900);
  assert.equal(parseTarget("1 200"), 1200);
  assert.equal(parseTarget("99999999999999999999"), null, "past 2^53");
  assert.equal(parseTarget(""), null);
});

test("campaign_tabs: All campaigns 6, Finding prospects 3, Paused 1, Complete 2", () => {
  const vm = load("Campaigns");
  assert.deepEqual(statusCounts(vm.campaigns), {
    all: 6,
    finding: 3,
    paused: 1,
    complete: 2,
  });
  const html = renderToStaticMarkup(createElement(CampaignsScreen, { vm }));
  for (const [label, n] of [
    ["All campaigns", 6],
    ["Finding prospects", 3],
    ["Paused", 1],
    ["Complete", 2],
  ])
    assert.match(
      html,
      new RegExp(`${label}<span[^>]*>${n}</span>`),
      `${label} ${n}`,
    );
});

test("campaign_tabs: a filter shows only that status", () => {
  const vm = load("Campaigns");
  assert.equal(filterCampaigns(vm.campaigns, "all").length, 6);
  assert.deepEqual(
    filterCampaigns(vm.campaigns, "paused").map((c) => c.name),
    ["Car services"],
  );
  assert.equal(filterCampaigns(vm.campaigns, "complete").length, 2);
  const html = renderToStaticMarkup(
    createElement(CampaignsScreen, { vm: { ...vm, filter: "paused" } }),
  );
  assert.match(html, /Car services/);
  assert.doesNotMatch(html, /Upholstery|Locksmiths|Hair and beauty/);
  assert.match(html, /Search paused/);
  assert.doesNotMatch(html, /Search complete/);
});

test("progress_bar: 412 of 500 found fills 82.4 percent, the footer reads 380, 22 and 9", () => {
  const vm = load("Campaigns");
  const html = renderToStaticMarkup(createElement(CampaignsScreen, { vm }));
  assert.match(html, /412 of 500 found/);
  const fills = [
    ...html.matchAll(
      /aria-valuemax="(\d+)" aria-valuenow="(\d+)"[^>]*><div[^>]*style="width:([\d.]+)%"/g,
    ),
  ].map((m) => ({ max: Number(m[1]), now: Number(m[2]), width: Number(m[3]) }));
  assert.equal(fills.length, 6, "one bar per campaign");
  assert.deepEqual([fills[0].now, fills[0].max], [412, 500]);
  assert.ok(Math.abs(fills[0].width - 82.4) < 1e-6, `fill ${fills[0].width}`);
  assert.ok(Math.abs(fills[3].width - 66.6666667) < 1e-4, "400 of 600");
  assert.equal(fills[4].width, 100, "300 of 300");
  assert.match(html, />380<\/span><span[^>]*>offers sent</);
  assert.match(html, />22<\/span><span[^>]*>said Build it</);
  assert.match(html, />9<\/span><span[^>]*>paying</);
});
