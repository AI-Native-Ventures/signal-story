// entrepreneur/Tip behaviour: the tour shows mark 1 of 4 when the server has not recorded "calls" as seen, Next walks the
// four marks, Skip (and the last Done) tell the app once and the tour closes, and a seen tour never shows.
// Pixels and exact copy: `pnpm -C portals/entrepreneur test:screens --grep Tip`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import type { FirstVisitTipsVm } from "./FirstVisitTips.vm.ts";

const fixture: FirstVisitTipsVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/entrepreneur/Tip.json",
    ),
    "utf8",
  ),
);

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

before(() => {
  Object.assign(globalThis, {
    document: dom.window.document,
    window: dom.window,
    HTMLElement: dom.window.HTMLElement,
    Node: dom.window.Node,
    IS_REACT_ACT_ENVIRONMENT: true,
  });
});

afterEach(async () => {
  const { cleanup } = await import("@testing-library/react");
  cleanup();
});

after(() => dom.window.close());

async function draw(vm: FirstVisitTipsVm) {
  const { createElement } = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const { FirstVisitTipsScreen } = await import("./FirstVisitTips.tsx");
  let seen = 0;
  render(
    createElement(FirstVisitTipsScreen, {
      vm,
      onSeen: () => {
        seen += 1;
      },
    }),
  );
  return { fireEvent, seen: () => seen, body: within(document.body) };
}

test("not yet seen: the tour opens on mark 1 of 4 over the calls list", async () => {
  const { body } = await draw(fixture);
  assert.ok(body.getByRole("dialog"));
  assert.ok(body.getByText("1 of 4"));
  assert.ok(body.getByText("Start at the top"));
  assert.ok(
    body.getByText(
      "The business that has waited longest for a person is first. Tap it to see what to say.",
    ),
  );
  assert.ok(body.getByText("Jozi Tiles"), "the list is behind the tour");
});

test("already seen: no tour at all", async () => {
  const { body } = await draw({ ...fixture, tipsSeen: ["calls"] });
  assert.equal(body.queryByRole("dialog"), null);
  assert.ok(body.getByText("Jozi Tiles"));
});

test("a different tour in tipsSeen does not hide this one", async () => {
  const { body } = await draw({ ...fixture, tipsSeen: ["clients"] });
  assert.ok(body.getByRole("dialog"));
});

test("Skip tells the app once, closes the tour and it does not come back", async () => {
  const { body, fireEvent, seen } = await draw(fixture);
  fireEvent.click(body.getByRole("button", { name: "Skip" }));
  assert.equal(seen(), 1);
  assert.equal(body.queryByRole("dialog"), null);
});

test("Next walks the four marks and the last one says Done and tells the app once", async () => {
  const { body, fireEvent, seen } = await draw(fixture);
  for (const n of [2, 3, 4]) {
    fireEvent.click(body.getByRole("button", { name: "Next" }));
    assert.ok(body.getByText(`${n} of 4`));
    assert.equal(seen(), 0, "the app is told only at the end");
  }
  fireEvent.click(body.getByRole("button", { name: "Done" }));
  assert.equal(seen(), 1);
  assert.equal(body.queryByRole("dialog"), null);
});

test("Escape skips the tour like Skip does", async () => {
  const { body, fireEvent, seen } = await draw(fixture);
  fireEvent.keyDown(body.getByRole("dialog"), { key: "Escape" });
  assert.equal(seen(), 1);
  assert.equal(body.queryByRole("dialog"), null);
});
