// P6-T05: the New channel screen. The look is checked by the board pixel check
// (pnpm -C desktop test:screens --grep ChannelNew); this is what the form promises and what a person does.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";
import { agentOrder, emptyVm, slugOf } from "./NewChannelScreen.vm.ts";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});
const fixture = JSON.parse(
  readFileSync(
    fileURLToPath(
      new URL(
        "../../../../../ui-refs/fixtures/admin/ChannelNew.json",
        import.meta.url,
      ),
    ),
    "utf8",
  ),
);
const fromFixture = () => structuredClone(fixture);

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

async function show(props) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { NewChannelScreen } = await import("./NewChannelScreen.tsx");
  const view = rtl.render(createElement(NewChannelScreen, props));
  const rerender = (next) =>
    view.rerender(createElement(NewChannelScreen, next));
  return { ...rtl, rerender, unmount: view.unmount };
}

const make = (t) => t.screen.getByRole("button", { name: "Make the channel" });
const chip = (t, name) => t.screen.getByRole("button", { name });
const name = (t) => t.screen.getByLabelText("Name");
const deferred = () => {
  let resolve;
  let reject;
  const promise = new Promise((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
};

test("agent toggles in board order", () => {
  assert.deepEqual(agentOrder(fromFixture()), [
    "designer",
    "publisher",
    "success",
    "bookkeeper",
    "scout",
    "messenger",
    "support",
  ]);
  // Whatever order the VM's keys are in, the board's order wins, and an agent the VM does not list is left out.
  assert.deepEqual(
    agentOrder({ agents: { support: true, designer: false, scout: true } }),
    ["designer", "scout", "support"],
  );
});

test("slug preview", () => {
  assert.equal(slugOf("Going live"), "going-live");
  assert.equal(slugOf("  Q&A / Money  "), "q-a-money");
  assert.equal(slugOf("Café Ünï"), "cafe-uni");
  assert.equal(slugOf("---"), "");
});

test("defaults: post when all three on, tell me is 'named'", () => {
  assert.deepEqual(emptyVm().postWhen, {
    start: true,
    needsPerson: true,
    finished: true,
  });
  assert.equal(emptyVm().tellMe, "named");
  assert.equal(Object.values(emptyVm().agents).some(Boolean), false);
});

test("the screen draws the agent chips in board order with the VM's picks pressed", async () => {
  const vm = fromFixture();
  vm.agents = Object.fromEntries(Object.entries(vm.agents).reverse());
  const t = await show({ vm });
  const group = t.screen.getByRole("group", { name: "Agents in it" });
  const chips = [...group.querySelectorAll("button")];
  assert.deepEqual(
    chips.map((b) => [b.textContent, b.getAttribute("aria-pressed")]),
    [
      ["Designer", "true"],
      ["Publisher", "true"],
      ["Success", "true"],
      ["Bookkeeper", "false"],
      ["Scout", "false"],
      ["Messenger", "false"],
      ["Support", "false"],
    ],
  );
});

test("submit hands over the form: trimmed name and its address, agents in board order, the switches and the pick", async () => {
  const drafts = [];
  const t = await show({
    vm: fromFixture(),
    onSubmit: (d) => void drafts.push(d),
  });
  t.fireEvent.change(name(t), { target: { value: "  Going live  " } });
  t.fireEvent.change(t.screen.getByLabelText("What it is for"), {
    target: { value: " Launch day " },
  });
  t.fireEvent.click(chip(t, "Support")); // on
  t.fireEvent.click(chip(t, "Publisher")); // off
  t.fireEvent.click(
    t.screen.getByRole("switch", { name: "Work on it starts" }),
  ); // on (it started off)
  t.fireEvent.click(t.screen.getByRole("switch", { name: "Work is finished" })); // off
  t.fireEvent.click(t.screen.getByRole("button", { name: "Every new thread" }));
  t.fireEvent.click(make(t));
  assert.deepEqual(drafts, [
    {
      name: "Going live",
      slug: "going-live",
      purpose: "Launch day",
      agents: ["designer", "success", "support"],
      postWhen: { start: true, needsPerson: true, finished: false },
      tellMe: "every_thread",
    },
  ]);
});

test("the switches and chips start from the VM", async () => {
  const t = await show({ vm: fromFixture() });
  const on = (n) =>
    t.screen.getByRole("switch", { name: n }).getAttribute("aria-checked");
  assert.equal(on("Work on it starts"), "false");
  assert.equal(on("Something needs a person"), "true");
  assert.equal(on("Work is finished"), "true");
  assert.equal(
    t.screen
      .getByRole("button", { name: "Only when I am named" })
      .getAttribute("aria-pressed"),
    "true",
  );
});

test("tell me: one is always picked, and pressing the picked one keeps it", async () => {
  const drafts = [];
  const t = await show({
    vm: fromFixture(),
    onSubmit: (d) => void drafts.push(d.tellMe),
  });
  const pressed = () =>
    ["Only when I am named", "Every new thread", "Never"].map((n) =>
      t.screen.getByRole("button", { name: n }).getAttribute("aria-pressed"),
    );
  assert.deepEqual(pressed(), ["true", "false", "false"]);
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Only when I am named" }),
  );
  assert.deepEqual(pressed(), ["true", "false", "false"]);
  t.fireEvent.click(t.screen.getByRole("button", { name: "Never" }));
  assert.deepEqual(pressed(), ["false", "false", "true"]);
  t.fireEvent.click(make(t));
  assert.deepEqual(drafts, ["never"]);
});

test("an empty name is not handed over: the name field says so, and typing clears it", async () => {
  const drafts = [];
  const t = await show({
    vm: { ...fromFixture(), name: "" },
    onSubmit: (d) => void drafts.push(d),
  });
  assert.equal(t.screen.queryByText("Add your name"), null);
  t.fireEvent.click(make(t));
  t.fireEvent.change(name(t), { target: { value: "   " } });
  t.fireEvent.click(make(t));
  assert.deepEqual(drafts, []);
  assert.ok(t.screen.getByText("Add your name"));
  assert.equal(name(t).getAttribute("aria-invalid"), "true");
  t.fireEvent.change(name(t), { target: { value: "money" } });
  assert.equal(t.screen.queryByText("Add your name"), null);
  t.fireEvent.click(make(t));
  assert.equal(drafts.length, 1);
});

test("a refused submit moves focus to the Name field, and the field points at its error", async () => {
  const t = await show({
    vm: { ...fromFixture(), name: "" },
    onSubmit: () => {},
  });
  make(t).focus();
  assert.equal(document.activeElement, make(t));
  t.fireEvent.click(make(t));
  assert.equal(document.activeElement, name(t), "focus is on the Name field");
  assert.equal(name(t).getAttribute("aria-invalid"), "true");
  const described = document.getElementById(
    name(t).getAttribute("aria-describedby"),
  );
  assert.equal(described?.textContent, "Add your name");
  // A second refusal brings focus back to the field when it has wandered off.
  make(t).focus();
  t.fireEvent.click(make(t));
  assert.equal(document.activeElement, name(t));
});

test("a name with no letters or digits has no address, so it is refused like an empty one", async () => {
  for (const bad of ["!!!", "---", "\u{1F680}\u{1F680}", " / "]) {
    const drafts = [];
    const t = await show({
      vm: { ...fromFixture(), name: "" },
      onSubmit: (d) => void drafts.push(d),
    });
    t.fireEvent.change(name(t), { target: { value: bad } });
    t.fireEvent.click(make(t));
    assert.deepEqual(drafts, [], `${JSON.stringify(bad)} is not sent`);
    assert.ok(
      t.screen.getByText("Add your name"),
      `${JSON.stringify(bad)} shows the empty-name error`,
    );
    assert.equal(document.activeElement, name(t));
    t.fireEvent.change(name(t), { target: { value: `${bad}a` } });
    t.fireEvent.click(make(t));
    assert.equal(
      drafts.length,
      1,
      `${JSON.stringify(bad)} plus a letter is sent`,
    );
    assert.equal(drafts[0].slug, "a");
    t.unmount();
  }
});

test("Enter in the Name field makes the channel (the box is a form), and Cancel does not", async () => {
  const drafts = [];
  const t = await show({
    vm: fromFixture(),
    onSubmit: (d) => void drafts.push(d.slug),
  });
  t.fireEvent.submit(name(t).closest("form"));
  assert.deepEqual(drafts, ["royal-funeral"]);
  t.fireEvent.click(t.screen.getByRole("link", { name: "Cancel" }));
  assert.deepEqual(drafts, ["royal-funeral"]);
});

test("a name the server refused shows its error until the name changes", async () => {
  const t = await show({ vm: { ...fromFixture(), error: "name_taken" } });
  assert.ok(t.screen.getByText("That name is already a channel"));
  assert.equal(name(t).getAttribute("aria-invalid"), "true");
  t.fireEvent.change(name(t), { target: { value: "royal-funeral-2" } });
  assert.equal(t.screen.queryByText("That name is already a channel"), null);
});

test("the VM's error is the VM's: a new VM with no error clears it", async () => {
  const t = await show({
    vm: { ...fromFixture(), error: "name_empty", name: "" },
  });
  assert.ok(t.screen.getByText("Add your name"));
  t.rerender({ vm: { ...fromFixture(), name: "" } });
  assert.equal(t.screen.queryByText("Add your name"), null);
});

test("a second submit (Enter in a field) while the send is pending does nothing", async () => {
  const first = deferred();
  const calls = [];
  const t = await show({
    vm: fromFixture(),
    onSubmit: (d) => {
      calls.push(d.slug);
      return first.promise;
    },
  });
  const form = name(t).closest("form");
  t.fireEvent.submit(form);
  t.fireEvent.submit(form);
  assert.deepEqual(calls, ["royal-funeral"], "the second submit is dropped");
  await t.act(async () => {
    first.resolve();
    await first.promise;
  });
  t.fireEvent.submit(form);
  assert.equal(calls.length, 2, "free again once the send settled");
});

test("the empty-name error clears when the name changes and returns only on a new refused submit", async () => {
  const t = await show({
    vm: { ...fromFixture(), name: "" },
    onSubmit: () => {},
  });
  t.fireEvent.click(make(t));
  assert.ok(t.screen.getByText("Add your name"));
  // Still blank after an edit ("!!!" has no address): the error is gone until the next refused submit.
  t.fireEvent.change(name(t), { target: { value: "!!!" } });
  assert.ok(!t.screen.queryByText("Add your name"), "the error is gone");
  assert.equal(name(t).getAttribute("aria-invalid"), null);
  t.fireEvent.click(make(t));
  assert.ok(t.screen.getByText("Add your name"));
  // Typing a good name and then deleting it again does not bring the old error back.
  t.fireEvent.change(name(t), { target: { value: "money" } });
  t.fireEvent.change(name(t), { target: { value: "" } });
  assert.ok(!t.screen.queryByText("Add your name"), "the error is gone");
  t.fireEvent.click(make(t));
  assert.ok(t.screen.getByText("Add your name"));
});

test("make the channel is busy while a send is pending, sends once, and frees itself when it fails", async () => {
  const first = deferred();
  const calls = [];
  const t = await show({
    vm: fromFixture(),
    onSubmit: (d) => {
      calls.push(d.slug);
      return calls.length === 1 ? first.promise : new Promise(() => {});
    },
  });
  t.fireEvent.click(make(t));
  t.fireEvent.click(make(t));
  assert.deepEqual(calls, ["royal-funeral"]);
  assert.equal(make(t).getAttribute("aria-busy"), "true");
  await t.act(async () => {
    first.reject(new Error("offline"));
    await first.promise.catch(() => {});
  });
  assert.equal(make(t).getAttribute("aria-busy"), null);
  t.fireEvent.click(make(t));
  assert.equal(calls.length, 2);
});

test("fields follow the VM when it changes, and keep an edit when it does not", async () => {
  const t = await show({ vm: fromFixture() });
  t.fireEvent.change(name(t), { target: { value: "typed" } });
  // The same VM in a new object leaves the typing alone.
  t.rerender({ vm: fromFixture() });
  assert.equal(name(t).value, "typed");
  // A different VM replaces it.
  t.rerender({ vm: { ...fromFixture(), name: "from-server" } });
  assert.equal(name(t).value, "from-server");
});

test("Cancel is a link back to the channels", async () => {
  const t = await show({ vm: fromFixture() });
  assert.equal(
    t.screen.getByRole("link", { name: "Cancel" }).getAttribute("href"),
    "#channels",
  );
});
