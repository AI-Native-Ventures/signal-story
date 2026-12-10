// P6-T47: one job. Its steps and facts as drawn, the two actions (Open the preview, Run it again once at a time), and the trail.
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

const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

async function show(props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { JobScreen } = await import("./JobScreen.tsx");
  const make = (p) =>
    createElement(JobScreen, { vm: fromFixture("Job"), ...props, ...p });
  const view = rtl.render(make({}));
  return { ...rtl, rerender: (p) => view.rerender(make(p)) };
}

test("job steps add up to the time it took", () => {
  const vm = fromFixture("Job");
  assert.deepEqual(
    vm.steps.map((s) => s.minutes),
    [1, 2, 1, 14, 9, 4],
  );
  assert.equal(
    vm.steps.reduce((sum, x) => sum + x.minutes, 0),
    31,
  );
  assert.deepEqual(
    vm.steps.filter((s) => s.warn).map((s) => s.label),
    ["Checked its own work"],
  );
  assert.deepEqual(vm.facts, {
    started: "Today, 08:30",
    took: "31 minutes",
    costCents: 900,
    ranOn: "Ada's MacBook Pro",
    askedBy: "Owner said Build it",
    used: [
      "Google listing",
      "Facebook page",
      "Website hosting",
      "The design canvas",
    ],
  });
  assert.deepEqual(vm.actions, ["open_preview", "run_again"]);
});

test("the screen writes the steps, the facts and what it used", async () => {
  const t = await show();
  const steps = t
    .within(t.screen.getByRole("region", { name: "What it did" }))
    .getAllByRole("listitem");
  assert.equal(steps.length, 6);
  assert.ok(steps[0].textContent.includes("Read her Google listing"));
  assert.ok(
    steps[0].textContent.includes("Name, address, hours, 3 photos, 18 reviews"),
  );
  assert.ok(steps[0].textContent.includes("1 min"));
  assert.ok(steps[3].textContent.includes("14 min"));
  const facts = t.screen.getByRole("region", { name: "This job" }).textContent;
  for (const word of [
    "Today, 08:30",
    "31 minutes",
    "R9",
    "Ada's MacBook Pro",
    "Owner said Build it",
  ]) {
    assert.ok(facts.includes(word), word);
  }
  const used = t
    .within(t.screen.getByRole("region", { name: "It used" }))
    .getAllByRole("listitem");
  assert.deepEqual(
    used.map((i) => i.textContent),
    ["Google listing", "Facebook page", "Website hosting", "The design canvas"],
  );
});

test("two steps that read alike are two rows, with no key warning, and stay right when the list changes", async () => {
  const errors = [];
  const original = console.error;
  console.error = (...args) => errors.push(args.join(" "));
  try {
    const vm = fromFixture("Job");
    const [, , again, last] = vm.steps;
    vm.steps = [again, again, last];
    vm.facts.used = ["Google listing", "Google listing"];
    const t = await show({ vm });
    const rows = () =>
      t
        .within(t.screen.getByRole("region", { name: "What it did" }))
        .getAllByRole("listitem");
    assert.equal(rows().length, 3);
    assert.equal(
      t
        .within(t.screen.getByRole("region", { name: "It used" }))
        .getAllByRole("listitem").length,
      2,
    );
    const shorter = { ...vm, steps: [again, last] };
    t.rerender({ vm: shorter });
    assert.equal(rows().length, 2);
  } finally {
    console.error = original;
  }
  assert.deepEqual(
    errors.filter((e) => e.includes("same key")),
    [],
  );
});

test("a step that warns draws the alert marker, with a name; the others say done", async () => {
  const t = await show();
  const steps = t
    .within(t.screen.getByRole("region", { name: "What it did" }))
    .getAllByRole("listitem");
  assert.equal(
    t.within(steps[5]).getByRole("img").getAttribute("aria-label"),
    "Needs attention",
  );
  assert.equal(t.within(steps[5]).getByRole("img").textContent, "!");
  assert.equal(
    t.within(steps[0]).getByRole("img").getAttribute("aria-label"),
    "Done",
  );
});

test("the title, the state and the trail back to the agent", async () => {
  const t = await show();
  assert.equal(
    t.screen.getByRole("heading", { level: 1 }).textContent,
    "Website and first posts, Zodwa Hair Studio",
  );
  assert.ok(document.body.textContent.includes("Held back"));
  const trail = t.screen.getByRole("navigation", { name: "Breadcrumb" });
  const links = t.within(trail).getAllByRole("link");
  assert.deepEqual(
    links.map((l) => [l.textContent, l.getAttribute("href")]),
    [
      ["Agents", "#agents/overview"],
      ["Designer", "#agent/designer/profile"],
      ["Work", "#agent/designer/work"],
    ],
  );
});

test("Open the preview is a link and a plain click reports it", async () => {
  const log = [];
  const t = await show({ onOpenPreview: () => log.push("preview") });
  const link = t.screen.getByRole("link", { name: "Open the preview" });
  assert.ok(link.getAttribute("href"));
  t.fireEvent.click(link);
  assert.deepEqual(log, ["preview"]);
  t.fireEvent.click(link, { metaKey: true });
  assert.deepEqual(log, ["preview"]);
});

test("a view model with one action draws only that action", async () => {
  const vm = fromFixture("Job");
  vm.actions = ["run_again"];
  const t = await show({ vm });
  assert.equal(
    t.screen.queryByRole("link", { name: "Open the preview" }),
    null,
  );
  assert.ok(t.screen.getByRole("button", { name: "Run it again" }));
});

test("Run it again runs once, shows its ring while it waits, and ignores a second press", async () => {
  let calls = 0;
  let release;
  const t = await show({
    onRunAgain: () => {
      calls += 1;
      return new Promise((resolve) => {
        release = resolve;
      });
    },
  });
  const button = t.screen.getByRole("button", { name: "Run it again" });
  t.fireEvent.click(button);
  t.fireEvent.click(button);
  assert.equal(calls, 1);
  assert.equal(button.getAttribute("aria-busy"), "true");
  release();
  await t.waitFor(() =>
    assert.notEqual(button.getAttribute("aria-busy"), "true"),
  );
  t.fireEvent.click(button);
  assert.equal(calls, 2);
  release();
  await flush();
});

test("a refused Run it again says so and can be pressed again", async () => {
  let calls = 0;
  const t = await show({
    onRunAgain: async () => {
      calls += 1;
      if (calls === 1) throw new Error("offline");
    },
  });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Run it again" }));
  const alert = await t.screen.findByRole("alert");
  assert.equal(alert.textContent, "That did not go through. Try again.");
  t.fireEvent.click(t.screen.getByRole("button", { name: "Run it again" }));
  await flush();
  assert.equal(calls, 2);
  assert.equal(t.screen.queryByRole("alert"), null);
});
