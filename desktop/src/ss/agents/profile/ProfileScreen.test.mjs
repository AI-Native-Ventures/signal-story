// P6-T45: one agent's Profile tab. The figures as drawn, and what a person does: Open (banner and rows), the On switch,
// Pause, Talk to the agent, and a view model without a banner.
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
  "../../../../../ui-refs/fixtures/admin",
);
const fromFixture = (name) =>
  JSON.parse(readFileSync(path.join(fixtures, `${name}.json`), "utf8"));

async function show(props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { ProfileScreen } = await import("./ProfileScreen.tsx");
  const make = (p) =>
    createElement(ProfileScreen, { vm: fromFixture("Agent"), ...props, ...p });
  const view = rtl.render(make({}));
  return { ...rtl, rerender: (p) => view.rerender(make(p)) };
}

test("designer metrics as drawn", () => {
  const vm = fromFixture("Agent");
  assert.deepEqual(
    vm.metrics.map((m) => [m.label, m.value]),
    [
      ["Previews, last 30 days", "112"],
      ["Passed its own checks", "94%"],
      ["Owners who paid after seeing one", "38%"],
      ["Time to build one", "4 hours"],
      ["Cost for one", "R8"],
    ],
  );
});

test("held back banner and doing now", () => {
  const vm = fromFixture("Agent");
  assert.equal(
    vm.heldBack?.text,
    "Held back Zodwa Hair Studio: the photos do not match the business.",
  );
  assert.deepEqual(vm.doingNow, [
    { business: "Jozi Glass", place: "Tembisa", what: "Building, 40 min in" },
    {
      business: "Mpho Catering",
      place: "Soweto",
      what: "Checking its own work",
    },
  ]);
  assert.equal(vm.waiting, 3);
  assert.equal(vm.perDay.length, 14);
});

test("latest work rows", () => {
  const vm = fromFixture("Agent");
  assert.deepEqual(
    vm.latest.map((r) => [r.business, r.result, r.took, r.costCents]),
    [
      ["Zodwa Hair Studio", "Held back", "3 h 50", 900],
      ["Royal Furniture Repair", "Sent to owner", "4 h 05", 800],
      ["Bravo Upholstery", "Owner opened it", "3 h 40", 700],
      ["Tembisa Spares", "Owner paid", "4 h 20", 800],
    ],
  );
});

test("about card", () => {
  const { about } = fromFixture("Agent");
  assert.equal(about.started, "July 2026");
  assert.equal(about.instructionsVersion, 12);
  assert.equal(about.instructionsDate, "3 December");
  assert.equal(about.answersTo, "Ada");
  assert.equal(about.worksWith.length, 3);
  assert.equal(about.canUse.length, 5);
});

test("the screen writes what the vm holds", async () => {
  await show();
  const text = document.body.textContent;
  for (const word of [
    "Version 12, 3 December",
    "Waiting to start",
    "R9",
    "Zodwa Hair Studio",
    "Last 14 days",
    "Previews a day",
    "Google listing and photos",
  ]) {
    assert.ok(text.includes(word), word);
  }
});

test("Open on the banner and on each row reports that job", async () => {
  const opened = [];
  const t = await show({ onOpenJob: (id) => opened.push(id) });
  const banner = t.screen.getByRole("alert");
  t.fireEvent.click(t.within(banner).getByRole("button", { name: "Open" }));
  assert.deepEqual(opened, ["job-zodwa"]);
  const table = t.screen.getByRole("table", { name: "Latest work" });
  const buttons = t.within(table).getAllByRole("button", { name: "Open" });
  assert.equal(buttons.length, 4);
  for (const b of buttons) t.fireEvent.click(b);
  assert.deepEqual(opened.slice(1), [
    "job-zodwa",
    "job-royal",
    "job-bravo",
    "job-tembisa",
  ]);
});

test("no banner when nothing was held back", async () => {
  const vm = fromFixture("Agent");
  delete vm.heldBack;
  const t = await show({ vm });
  assert.equal(t.screen.queryByRole("alert"), null);
  assert.ok(
    !document.body.textContent.includes(
      "Held back Zodwa Hair Studio: the photos",
    ),
  );
});

test("the On switch reports and follows the view model", async () => {
  const calls = [];
  const t = await show({ onToggleOn: (on) => calls.push(on) });
  const sw = t.screen.getByRole("switch");
  assert.equal(sw.getAttribute("aria-checked"), "true");
  t.fireEvent.click(sw);
  assert.deepEqual(calls, [false]);
  assert.equal(sw.getAttribute("aria-checked"), "true");
  const vm = fromFixture("Agent");
  vm.agent.on = false;
  t.rerender({ vm });
  assert.equal(
    t.screen.getByRole("switch").getAttribute("aria-checked"),
    "false",
  );
});

test("Talk to the agent, Pause and the other tabs report", async () => {
  const log = [];
  const t = await show({
    onTalk: () => log.push("talk"),
    onPause: () => log.push("pause"),
    onTab: (tab) => log.push(`tab:${tab}`),
  });
  t.fireEvent.click(t.screen.getByRole("link", { name: "Talk to Designer" }));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Pause" }));
  t.fireEvent.click(t.screen.getByRole("link", { name: "Work" }));
  t.fireEvent.click(t.screen.getByRole("link", { name: "Profile" }));
  assert.deepEqual(log, ["talk", "pause", "tab:work"]);
});

test("another agent's metrics are data", async () => {
  const vm = fromFixture("Agent");
  vm.agent = { ...vm.agent, id: "scout", name: "Scout", status: "running" };
  delete vm.heldBack;
  vm.metrics = [{ label: "Businesses found", value: "60", hint: "today" }];
  await show({ vm });
  const text = document.body.textContent;
  assert.ok(text.includes("Businesses found"));
  assert.ok(!text.includes("Previews, last 30 days"));
});
