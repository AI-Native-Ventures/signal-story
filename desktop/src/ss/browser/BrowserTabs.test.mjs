// BrowserTabs (the five pill pages every Browser screen shares): board order, count badges from the prop, the active pill
// from the prop alone, and a plain click reports the page id.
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
  const { fireEvent, render, screen } = await import("@testing-library/react");
  const { BrowserTabs } = await import("./BrowserTabs.tsx");
  const view = render(createElement(BrowserTabs, props));
  const rerender = (next) => view.rerender(createElement(BrowserTabs, next));
  return { fireEvent, rerender, screen };
}

test("browser tabs and counts", async () => {
  const { browserTabLabels } = await import("./BrowserTabs.tsx");
  assert.deepEqual(browserTabLabels({ now: 3, approvals: 16 }), [
    "Now 3",
    "Approvals 16",
    "Sites and sign-ins",
    "Rules",
    "History",
  ]);
});

test("a count of nothing or zero draws no badge", async () => {
  const { browserTabLabels } = await import("./BrowserTabs.tsx");
  assert.deepEqual(browserTabLabels({}), [
    "Now",
    "Approvals",
    "Sites and sign-ins",
    "Rules",
    "History",
  ]);
  assert.deepEqual(browserTabLabels({ now: 0, approvals: 0 }), [
    "Now",
    "Approvals",
    "Sites and sign-ins",
    "Rules",
    "History",
  ]);
});

test("the counts on screen are the counts in the prop, in a badge beside the word", async () => {
  const { rerender, screen } = await show({
    active: "now",
    counts: { now: 3, approvals: 16 },
  });
  const badge = (word) =>
    screen.getByRole("link", { name: new RegExp(`^${word}`) }).lastElementChild
      ?.textContent;
  assert.equal(badge("Now"), "3");
  assert.equal(badge("Approvals"), "16");
  const rules = screen.getByRole("link", { name: "Rules" });
  assert.equal(rules.lastElementChild, null, "Rules has no badge");
  rerender({ active: "now", counts: { now: 4, approvals: 15 } });
  assert.equal(badge("Now"), "4");
  assert.equal(badge("Approvals"), "15");
});

test("the active pill follows the prop, and only that one is current", async () => {
  const { rerender, screen } = await show({ active: "approvals", counts: {} });
  const current = () =>
    screen
      .getAllByRole("link")
      .filter((a) => a.getAttribute("aria-current") === "page")
      .map((a) => a.textContent);
  assert.deepEqual(current(), ["Approvals"]);
  rerender({ active: "history", counts: {} });
  assert.deepEqual(current(), ["History"]);
});

test("a navigation named Browser pages holds the five links", async () => {
  const { screen } = await show({ active: "now", counts: {} });
  const nav = screen.getByRole("navigation", { name: "Browser pages" });
  assert.equal(nav.querySelectorAll("a").length, 5);
});

test("a plain click reports the page id once and a Cmd-click is left to the browser", async () => {
  const seen = [];
  const { fireEvent, screen } = await show({
    active: "now",
    counts: {},
    onNavigate: (id) => seen.push(id),
  });
  fireEvent.click(screen.getByRole("link", { name: "Sites and sign-ins" }));
  assert.deepEqual(seen, ["sites"]);
  fireEvent.click(screen.getByRole("link", { name: "Rules" }), {
    metaKey: true,
  });
  assert.deepEqual(seen, ["sites"]);
});

test("the source uses only the library and tokens, and no em-dash", () => {
  const file = "BrowserTabs.tsx";
  const source = readFileSync(path.join(here, file), "utf8");
  assert.deepEqual(scanScreenSource(file, source), []);
  assert.ok(!source.includes(String.fromCodePoint(0x2014)));
});
