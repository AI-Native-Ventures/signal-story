// P2-T03: interaction tests for the New campaign and All campaigns screens, in jsdom with @testing-library/react.
// Every test here fails when the wiring it names is removed (see the mutation run in P2-T03-report.md, Fix round 1).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

before(() => {
  Object.assign(globalThis, {
    document: dom.window.document,
    HTMLElement: dom.window.HTMLElement,
    IS_REACT_ACT_ENVIRONMENT: true,
    window: dom.window,
  });
});

afterEach(async () => {
  const { cleanup } = await import("@testing-library/react");
  cleanup();
});

after(() => dom.window.close());

const fixtures = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../../../../ui-refs/fixtures/admin",
);
const load = (name) =>
  JSON.parse(readFileSync(path.join(fixtures, `${name}.json`), "utf8"));

async function tools() {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { NewCampaignScreen } = await import("./NewCampaign.tsx");
  const { CampaignsScreen } = await import("./Campaigns.tsx");
  return { createElement, ...rtl, NewCampaignScreen, CampaignsScreen };
}

const startButton = (screen) =>
  screen.getByRole("button", { name: "Approve and start" });
const isDisabled = (el) => el.getAttribute("aria-disabled") === "true";

// ---------- New campaign ----------

test("approve_gate: ticking and unticking the box opens and closes the gate", async () => {
  const t = await tools();
  t.render(t.createElement(t.NewCampaignScreen, { vm: load("NewCampaign") }));
  const box = t.screen.getByRole("checkbox");
  assert.equal(box.getAttribute("aria-checked"), "true");
  assert.equal(isDisabled(startButton(t.screen)), false);
  t.fireEvent.click(box);
  assert.equal(box.getAttribute("aria-checked"), "false");
  assert.equal(isDisabled(startButton(t.screen)), true);
  t.fireEvent.click(box);
  assert.equal(isDisabled(startButton(t.screen)), false);
});

test("approve_gate: typing in target and budget opens and closes the gate", async () => {
  const t = await tools();
  t.render(t.createElement(t.NewCampaignScreen, { vm: load("NewCampaign") }));
  const target = t.screen.getByLabelText("Prospect target");
  const budget = t.screen.getByLabelText("Maximum search budget");
  const type = (el, value) => t.fireEvent.change(el, { target: { value } });
  const open = () => !isDisabled(startButton(t.screen));

  type(target, "");
  assert.equal(open(), false, "empty target");
  type(target, "abc");
  assert.equal(open(), false, "target is not a number");
  type(target, "250");
  assert.equal(open(), true, "target 250");
  type(budget, "");
  assert.equal(open(), false, "empty budget");
  type(budget, "R0");
  assert.equal(open(), false, "budget R0");
  type(budget, "R250");
  assert.equal(open(), true, "budget R250");
});

test("approve_gate: a number that is not a safe integer is not a target or a budget", async () => {
  const t = await tools();
  t.render(t.createElement(t.NewCampaignScreen, { vm: load("NewCampaign") }));
  const type = (label, value) =>
    t.fireEvent.change(t.screen.getByLabelText(label), { target: { value } });
  type("Prospect target", "99999999999999999999");
  assert.equal(isDisabled(startButton(t.screen)), true, "huge target");
  type("Prospect target", "500");
  assert.equal(isDisabled(startButton(t.screen)), false);
  type("Maximum search budget", "R90071992547409910");
  assert.equal(isDisabled(startButton(t.screen)), true, "huge budget");
});

test("onSubmit gets the exact draft, once, and never while the gate is closed", async () => {
  const t = await tools();
  const calls = [];
  t.render(
    t.createElement(t.NewCampaignScreen, {
      vm: load("NewCampaign"),
      onSubmit: (draft) => calls.push(draft),
    }),
  );
  const type = (label, value) =>
    t.fireEvent.change(t.screen.getByLabelText(label), { target: { value } });
  type("Campaign name", "Tyres, Soweto");
  type("Location", "Soweto");
  type("Prospect target", "1 200");
  type("Maximum search budget", "R250.50");
  type(/What makes a good fit/, "Has a cell number.");
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Custom furniture makers" }),
  );
  t.fireEvent.click(startButton(t.screen));
  assert.deepEqual(calls, [
    {
      name: "Tyres, Soweto",
      typeIds: ["furniture-upholstery"],
      location: "Soweto",
      target: 1200,
      fitNote: "Has a cell number.",
      budgetCents: 25050,
      budgetApproved: true,
    },
  ]);

  t.fireEvent.click(t.screen.getByRole("checkbox"));
  t.fireEvent.click(startButton(t.screen));
  type("Prospect target", "");
  t.fireEvent.click(t.screen.getByRole("checkbox"));
  t.fireEvent.click(startButton(t.screen));
  assert.equal(calls.length, 1, "a closed gate never submits");
});

test("a business type pill toggles and is part of the draft", async () => {
  const t = await tools();
  const calls = [];
  t.render(
    t.createElement(t.NewCampaignScreen, {
      vm: load("NewCampaign"),
      onSubmit: (draft) => calls.push(draft),
    }),
  );
  const pill = t.screen.getByRole("button", {
    name: "Custom furniture makers",
  });
  assert.equal(pill.getAttribute("aria-pressed"), "true");
  t.fireEvent.click(pill);
  assert.equal(pill.getAttribute("aria-pressed"), "false");
  t.fireEvent.click(pill);
  assert.equal(pill.getAttribute("aria-pressed"), "true");
  t.fireEvent.click(startButton(t.screen));
  assert.deepEqual(calls[0].typeIds, [
    "furniture-upholstery",
    "custom-furniture",
  ]);
});

test("Add a type is a plain button that calls onAddType, not a toggle", async () => {
  const t = await tools();
  let added = 0;
  t.render(
    t.createElement(t.NewCampaignScreen, {
      vm: load("NewCampaign"),
      onAddType: () => {
        added += 1;
      },
    }),
  );
  const add = t.screen.getByRole("button", { name: "Add a type" });
  assert.equal(add.hasAttribute("aria-pressed"), false);
  t.fireEvent.click(add);
  t.fireEvent.click(add);
  assert.equal(added, 2);
  assert.equal(add.hasAttribute("aria-pressed"), false, "still not a toggle");
});

test("a later view model replaces the form, and never keeps a type that left the screen", async () => {
  const t = await tools();
  const calls = [];
  const vm = load("NewCampaign");
  const element = (v) =>
    t.createElement(t.NewCampaignScreen, {
      vm: v,
      onSubmit: (draft) => calls.push(draft),
    });
  const view = t.render(element(vm));
  const nameField = () => t.screen.getByLabelText("Campaign name");

  t.fireEvent.change(nameField(), { target: { value: "Typed by hand" } });
  view.rerender(element({ ...vm, typeOptions: [...vm.typeOptions] }));
  assert.equal(
    nameField().value,
    "Typed by hand",
    "the same values in a new object do not clobber typing",
  );

  view.rerender(
    element({
      ...vm,
      name: "From the server",
      target: 300,
      budgetCents: 10000,
      typeOptions: [vm.typeOptions[0]],
      typeIds: ["furniture-upholstery"],
    }),
  );
  assert.equal(nameField().value, "From the server");
  assert.equal(t.screen.getByLabelText("Prospect target").value, "300");
  assert.equal(t.screen.getByLabelText("Maximum search budget").value, "R100");
  assert.equal(
    t.screen.queryByRole("button", { name: "Custom furniture makers" }),
    null,
  );
  t.fireEvent.click(startButton(t.screen));
  assert.deepEqual(calls[0].typeIds, ["furniture-upholstery"]);

  // A type picked locally, then removed from the options by a later view model, is not submitted.
  view.rerender(
    element({
      ...vm,
      name: "From the server",
      target: 300,
      budgetCents: 10000,
      typeOptions: [vm.typeOptions[0], { id: "tyres", label: "Tyre shops" }],
      typeIds: ["furniture-upholstery"],
    }),
  );
  t.fireEvent.click(t.screen.getByRole("button", { name: "Tyre shops" }));
  view.rerender(
    element({
      ...vm,
      name: "From the server",
      target: 300,
      budgetCents: 10000,
      typeOptions: [vm.typeOptions[0]],
      typeIds: ["furniture-upholstery", "tyres"],
    }),
  );
  t.fireEvent.click(startButton(t.screen));
  assert.deepEqual(calls.at(-1).typeIds, ["furniture-upholstery"]);
});

// ---------- All campaigns ----------

const cards = () =>
  [...document.querySelectorAll("a.ss-card-link")].map(
    (a) => a.querySelector("span")?.textContent,
  );
const chip = (t, name) =>
  t.screen.getByRole("button", { name: new RegExp(`^${name}`) });

test("campaign_tabs: clicking a chip shows only that status and calls onFilter", async () => {
  const t = await tools();
  const filters = [];
  t.render(
    t.createElement(t.CampaignsScreen, {
      vm: load("Campaigns"),
      onFilter: (f) => filters.push(f),
    }),
  );
  assert.equal(cards().length, 6);
  assert.equal(chip(t, "All campaigns").getAttribute("aria-pressed"), "true");

  t.fireEvent.click(chip(t, "Paused"));
  assert.deepEqual(cards(), ["Car services"]);
  assert.equal(chip(t, "Paused").getAttribute("aria-pressed"), "true");
  assert.equal(chip(t, "All campaigns").getAttribute("aria-pressed"), "false");

  t.fireEvent.click(chip(t, "Complete"));
  assert.deepEqual(cards(), ["Hair and beauty", "Funeral services"]);
  t.fireEvent.click(chip(t, "Finding prospects"));
  assert.equal(cards().length, 3);
  t.fireEvent.click(chip(t, "All campaigns"));
  assert.equal(cards().length, 6);
  assert.deepEqual(filters, ["paused", "complete", "finding", "all"]);
});

test("onOpen gets the campaign id on a plain click, and a Cmd-click is left to the browser", async () => {
  const t = await tools();
  const opened = [];
  t.render(
    t.createElement(t.CampaignsScreen, {
      vm: load("Campaigns"),
      onOpen: (id) => opened.push(id),
    }),
  );
  const link = t.screen.getByRole("link", { name: /Locksmiths/ });
  const notPrevented = t.fireEvent.click(link);
  assert.deepEqual(opened, ["locksmiths"]);
  assert.equal(notPrevented, false, "a plain click is handled, not followed");
  t.fireEvent.click(link, { metaKey: true });
  assert.deepEqual(opened, ["locksmiths"], "Cmd-click opens a new tab instead");
});

test("a later view model sets the tab, and the same filter in a new object keeps the person's choice", async () => {
  const t = await tools();
  const vm = load("Campaigns");
  const element = (v) => t.createElement(t.CampaignsScreen, { vm: v });
  const view = t.render(element(vm));
  t.fireEvent.click(chip(t, "Paused"));
  view.rerender(element({ ...vm, campaigns: [...vm.campaigns] }));
  assert.deepEqual(cards(), ["Car services"], "choice kept");
  view.rerender(element({ ...vm, filter: "complete" }));
  assert.deepEqual(cards(), ["Hair and beauty", "Funeral services"]);
  assert.equal(chip(t, "Complete").getAttribute("aria-pressed"), "true");
});
