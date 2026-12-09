// Outreach screen wiring: a click on "29 more" calls onOpenBucket(key), a click on a business calls onOpenLead(id), and a
// Cmd-click is left to the browser. Each of these fails if the handler is unwired (renderToStaticMarkup never clicks).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixture = JSON.parse(
  readFileSync(
    path.resolve(here, "../../../../ui-refs/fixtures/admin/Outreach.json"),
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
  const { render, screen, fireEvent } = await import("@testing-library/react");
  const { OutreachScreen } = await import("./Outreach.tsx");
  render(createElement(OutreachScreen, { vm: fixture, ...props }));
  return { screen, fireEvent };
}

test("clicking '29 more' calls onOpenBucket with that bucket's key, once, and stops the link", async () => {
  const opened = [];
  const { screen, fireEvent } = await show({
    onOpenBucket: (key) => opened.push(key),
  });
  const notPrevented = fireEvent.click(
    screen.getByRole("link", { name: "29 more" }),
  );
  assert.deepEqual(opened, ["next"]);
  assert.equal(notPrevented, false, "the click is handled, not followed");
  fireEvent.click(screen.getByRole("link", { name: "12 more" }));
  assert.deepEqual(opened, ["next", "ignored"]);
});

test("clicking a business calls onOpenLead with its id", async () => {
  const opened = [];
  const { screen, fireEvent } = await show({
    onOpenLead: (id) => opened.push(id),
  });
  fireEvent.click(screen.getByRole("link", { name: /Sunrise Upholstery/ }));
  fireEvent.click(screen.getByRole("link", { name: /Jozi Tiles/ }));
  assert.deepEqual(opened, ["lead-sunrise-upholstery", "lead-jozi-tiles"]);
});

test("a Cmd-click or Ctrl-click opens the link in the browser and calls nothing", async () => {
  const calls = [];
  const { screen, fireEvent } = await show({
    onOpenBucket: (key) => calls.push(key),
    onOpenLead: (id) => calls.push(id),
  });
  for (const mod of [{ metaKey: true }, { ctrlKey: true }]) {
    const more = fireEvent.click(
      screen.getByRole("link", { name: "29 more" }),
      mod,
    );
    const card = fireEvent.click(
      screen.getByRole("link", { name: /Sunrise Upholstery/ }),
      mod,
    );
    assert.equal(more, true, "not prevented");
    assert.equal(card, true, "not prevented");
  }
  assert.deepEqual(calls, []);
});

test("with no callback wired the click is not swallowed (the link still goes to its href)", async () => {
  const { screen, fireEvent } = await show();
  assert.equal(
    fireEvent.click(screen.getByRole("link", { name: "29 more" })),
    true,
  );
  assert.equal(
    fireEvent.click(screen.getByRole("link", { name: /Sunrise Upholstery/ })),
    true,
  );
});
