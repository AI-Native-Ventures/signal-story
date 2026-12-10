// AgentFrame (the header and tab strip every one-agent screen shares): the five tabs in board order, the active tab from
// the prop alone, the On switch and Pause reporting to the caller, and the switch following the view model (never local).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";
import { scanScreenSource } from "../../../../tools/pixel/ss-screen-rules.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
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

const DESIGNER = {
  id: "designer",
  name: "Designer",
  role: "Creative Director. Designs each website and first week of posts.",
  status: "needs-person",
  on: true,
};

async function show(props) {
  const { createElement } = await import("react");
  const { fireEvent, render, screen } = await import("@testing-library/react");
  const { AgentFrame } = await import("./AgentFrame.tsx");
  const make = (p) =>
    createElement(
      AgentFrame,
      { agent: DESIGNER, tab: "profile", ...p },
      createElement("p", { "data-testid": "body" }, "Page body"),
    );
  const view = render(make(props));
  return { fireEvent, rerender: (p) => view.rerender(make(p)), screen };
}

test("agent tabs in board order", async () => {
  const { agentTabLabels } = await import("./AgentFrame.tsx");
  assert.deepEqual(agentTabLabels(), [
    "Profile",
    "Instructions and limits",
    "Work",
    "History",
    "Talk",
  ]);
});

test("draws the trail, the name, the role line and the status chip from the agent", async () => {
  const { screen } = await show({});
  const trail = screen.getByRole("navigation", { name: "Breadcrumb" });
  assert.equal(trail.querySelector("a")?.textContent, "Agents");
  assert.equal(
    trail.querySelector('[aria-current="page"]')?.textContent,
    "Designer",
  );
  assert.equal(
    screen.getByRole("heading", { level: 1 }).textContent,
    "Designer",
  );
  assert.ok(screen.getByText(DESIGNER.role));
  assert.ok(screen.getByText("Needs a person"));
  assert.ok(screen.getByRole("img", { name: "Designer" }));
});

test("the status chip words follow the agent status", async () => {
  const { rerender, screen } = await show({});
  rerender({ agent: { ...DESIGNER, status: "running" } });
  assert.ok(screen.getByText("Running"));
  assert.equal(screen.queryByText("Needs a person"), null);
  rerender({ agent: { ...DESIGNER, status: "done" } });
  assert.ok(screen.getByText("Done"));
});

test("the active tab follows the prop, and only that one is current", async () => {
  const { rerender, screen } = await show({ tab: "work" });
  const nav = screen.getByRole("navigation", { name: "Agent pages" });
  const current = () =>
    [...nav.querySelectorAll("a")]
      .filter((a) => a.getAttribute("aria-current") === "page")
      .map((a) => a.textContent);
  assert.deepEqual(current(), ["Work"]);
  rerender({ tab: "rules" });
  assert.deepEqual(current(), ["Instructions and limits"]);
  rerender({ tab: "talk" });
  assert.deepEqual(current(), ["Talk"]);
});

test("clicking a tab reports its id once", async () => {
  const seen = [];
  const { fireEvent, screen } = await show({
    onNavigate: (id) => seen.push(id),
  });
  fireEvent.click(screen.getByRole("link", { name: "History" }));
  assert.deepEqual(seen, ["history"]);
  fireEvent.click(screen.getByRole("link", { name: "Work" }), {
    metaKey: true,
  });
  assert.deepEqual(seen, ["history"], "a Cmd-click opens a new tab instead");
});

test("Talk to <agent> is a link that reports the talk page", async () => {
  const seen = [];
  const { fireEvent, screen } = await show({
    onNavigate: (id) => seen.push(id),
  });
  const talk = screen.getByRole("link", { name: "Talk to Designer" });
  assert.ok(talk.getAttribute("href"));
  fireEvent.click(talk);
  assert.deepEqual(seen, ["talk"]);
});

test("the On switch shows the agent state and reports the new value", async () => {
  const seen = [];
  const { fireEvent, rerender, screen } = await show({
    onToggle: (on) => seen.push(on),
  });
  const toggle = screen.getByRole("switch", { name: "On" });
  assert.equal(toggle.getAttribute("aria-checked"), "true");
  fireEvent.click(toggle);
  assert.deepEqual(seen, [false]);
  // The view model has not changed, so the switch has not moved: it never keeps its own copy.
  assert.equal(
    screen.getByRole("switch", { name: "On" }).getAttribute("aria-checked"),
    "true",
  );
  rerender({
    agent: { ...DESIGNER, on: false },
    onToggle: (on) => seen.push(on),
  });
  const off = screen.getByRole("switch", { name: "On" });
  assert.equal(off.getAttribute("aria-checked"), "false");
  fireEvent.click(off);
  assert.deepEqual(seen, [false, true]);
});

test("Pause reports once per click", async () => {
  let paused = 0;
  const { fireEvent, screen } = await show({ onPause: () => paused++ });
  fireEvent.click(screen.getByRole("button", { name: "Pause" }));
  assert.equal(paused, 1);
  fireEvent.click(screen.getByRole("button", { name: "Pause" }));
  assert.equal(paused, 2);
});

test("a page's own content follows the tab strip", async () => {
  const { screen } = await show({});
  const nav = screen.getByRole("navigation", { name: "Agent pages" });
  const body = screen.getByTestId("body");
  assert.ok(
    nav.compareDocumentPosition(body) &
      dom.window.Node.DOCUMENT_POSITION_FOLLOWING,
  );
});

test("the source uses only the library and tokens, and no em-dash", () => {
  const file = "AgentFrame.tsx";
  const source = readFileSync(path.join(here, file), "utf8");
  assert.deepEqual(scanScreenSource(file, source), []);
  assert.ok(!source.includes(String.fromCodePoint(0x2014)));
});
