// Previews screen: the columns in board order, a column with a count of 0 not drawn, the four tiles, and the two ways out
// (a row, "Check a random preview"). Each interaction fails if its handler is unwired (renderToStaticMarkup never clicks).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixture = JSON.parse(
  readFileSync(
    path.resolve(here, "../../../../ui-refs/fixtures/admin/Previews.json"),
    "utf8",
  ),
);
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

async function show(props = {}) {
  const { createElement } = await import("react");
  const { render, screen, fireEvent, within } = await import(
    "@testing-library/react"
  );
  const { PreviewsScreen } = await import("./Previews.tsx");
  render(createElement(PreviewsScreen, { vm: fixture, ...props }));
  return { screen, fireEvent, within };
}

const headings = (screen) =>
  screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent);

test("the columns come in board order with their counts", async () => {
  const { screen } = await show();
  assert.deepEqual(headings(screen), [
    "Building",
    "Held back",
    "Sent, not opened",
    "Opened",
    "Change asked",
    "With an entrepreneur",
  ]);
  const counts = screen
    .getAllByRole("region")
    .map((region) => region.textContent ?? "");
  const lane = (title) => counts.find((text) => text.startsWith(title)) ?? "";
  assert.match(lane("Building"), /^Building2/);
  assert.match(lane("Sent, not opened"), /^Sent, not opened5/);
  assert.match(lane("Opened"), /^Opened8/);
  assert.match(lane("With an entrepreneur"), /^With an entrepreneur7/);
});

test("a column with a count of 0 is not drawn", async () => {
  const vm = {
    ...fixture,
    groups: fixture.groups.map((group) =>
      group.key === "held_back" || group.key === "change_asked"
        ? { ...group, count: 0, rows: [] }
        : group,
    ),
  };
  const { screen } = await show({ vm });
  assert.deepEqual(headings(screen), [
    "Building",
    "Sent, not opened",
    "Opened",
    "With an entrepreneur",
  ]);
});

test("the four tiles read 29, 83%, 38% and 1", async () => {
  const { screen } = await show();
  const tile = (label) =>
    screen
      .getAllByText(label)
      .find((el) => el.tagName === "DT")
      ?.closest("dl");
  assert.match(tile("Built this week").textContent, /29$/);
  assert.match(tile("Opened").textContent, /83%$/);
  assert.match(tile("Paid after opening").textContent, /38%$/);
  assert.match(tile("Held back").textContent, /1$/);
});

test("the badges are the library's: 72 hours soon, In chat and the held back reason", async () => {
  const { screen } = await show();
  assert.ok(screen.getByText("72 hours soon"));
  assert.ok(screen.getByText("In chat"));
  assert.ok(screen.getByText("Photos"));
});

test("a row calls onOpen with its id, once, and the link is not followed", async () => {
  const opened = [];
  const { screen, fireEvent } = await show({ onOpen: (id) => opened.push(id) });
  const followed = fireEvent.click(
    screen.getByRole("link", { name: /Zodwa Hair Studio/ }),
  );
  assert.deepEqual(opened, ["preview-zodwa-hair-studio"]);
  assert.equal(followed, false, "the click is handled, not followed");
  fireEvent.click(screen.getByRole("link", { name: /Mabena Welding/ }));
  assert.deepEqual(opened, [
    "preview-zodwa-hair-studio",
    "preview-mabena-welding",
  ]);
});

test("Check a random preview calls onRandom once", async () => {
  let calls = 0;
  const { screen, fireEvent } = await show({
    onRandom: () => {
      calls += 1;
    },
  });
  fireEvent.click(screen.getByRole("link", { name: "Check a random preview" }));
  assert.equal(calls, 1);
});

test("a Cmd-click or Ctrl-click on a row or the random link is left to the browser", async () => {
  const calls = [];
  const { screen, fireEvent } = await show({
    onOpen: (id) => calls.push(id),
    onRandom: () => calls.push("random"),
  });
  for (const mod of [{ metaKey: true }, { ctrlKey: true }]) {
    fireEvent.click(screen.getByRole("link", { name: /Kasi Coals/ }), mod);
    fireEvent.click(
      screen.getByRole("link", { name: "Check a random preview" }),
      mod,
    );
  }
  assert.deepEqual(calls, []);
});
