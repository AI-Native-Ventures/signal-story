// AgentsSubNav (the five pages every Agents screen shares): board order, the active item comes from the prop alone, and a
// plain click reports the page id. Each assertion fails if the wiring is removed (a static string match would not).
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

async function show(props) {
  const { createElement } = await import("react");
  const { fireEvent, render, screen, within } = await import(
    "@testing-library/react"
  );
  const { AgentsSubNav } = await import("./AgentsSubNav.tsx");
  const view = render(createElement(AgentsSubNav, props));
  const rerender = (next) => view.rerender(createElement(AgentsSubNav, next));
  return { fireEvent, rerender, screen, within };
}

test("labels in board order", async () => {
  const { agentsSubNavLabels } = await import("./AgentsSubNav.tsx");
  assert.deepEqual(agentsSubNavLabels(), [
    "Overview",
    "Budgets and schedules",
    "Tools",
    "Browser",
    "How much they ask",
  ]);
});

test("draws one navigation of five links in board order", async () => {
  const { screen } = await show({ active: "overview" });
  const nav = screen.getByRole("navigation", { name: "Agents pages" });
  const links = [...nav.querySelectorAll("a")];
  assert.deepEqual(
    links.map((a) => a.textContent),
    [
      "Overview",
      "Budgets and schedules",
      "Tools",
      "Browser",
      "How much they ask",
    ],
  );
  assert.equal(new Set(links.map((a) => a.getAttribute("href"))).size, 5);
});

test("the active item follows the prop, and only that one is current", async () => {
  const { rerender, screen } = await show({ active: "browser" });
  const current = () =>
    screen
      .getAllByRole("link")
      .filter((a) => a.getAttribute("aria-current") === "page")
      .map((a) => a.textContent);
  assert.deepEqual(current(), ["Browser"]);
  rerender({ active: "autonomy" });
  assert.deepEqual(current(), ["How much they ask"]);
  rerender({ active: "control" });
  assert.deepEqual(current(), ["Budgets and schedules"]);
});

test("a plain click reports the page id once and a Cmd-click is left to the browser", async () => {
  const seen = [];
  const { fireEvent, screen } = await show({
    active: "overview",
    onNavigate: (id) => seen.push(id),
  });
  fireEvent.click(screen.getByRole("link", { name: "Tools" }));
  assert.deepEqual(seen, ["tools"]);
  fireEvent.click(screen.getByRole("link", { name: "Browser" }), {
    metaKey: true,
  });
  assert.deepEqual(seen, ["tools"], "a modified click opens a new tab instead");
});

test("the source uses only the library and tokens, and no em-dash", () => {
  const file = "AgentsSubNav.tsx";
  const source = readFileSync(path.join(here, file), "utf8");
  assert.deepEqual(scanScreenSource(file, source), []);
  assert.ok(!source.includes(String.fromCodePoint(0x2014)));
});
