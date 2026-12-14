// entrepreneur/HelpSheet behaviour: the sheet's steps and guide link, Close, and the live Modal that opens from the top bar
// help icon on any screen. The pixels and the exact copy are checked by `pnpm -C portals/entrepreneur test:screens`
// (visual entry entrepreneur/HelpSheet).
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { domPage, fixture, testing } from "../../tests/unit/callDom.ts";
import type { HelpSheetVm, HelpTopicVm } from "./HelpSheet.vm.ts";

const board = fixture<HelpSheetVm>("HelpSheet");

const page = domPage();
before(() => page.install());
afterEach(() => page.cleanup());
after(() => page.close());

type ScreenProps = {
  onClose?: () => void;
  onNavigate?: (href: string, event: { preventDefault(): void }) => void;
};

async function drawScreen(vm: HelpSheetVm, props: ScreenProps = {}) {
  const lib = await testing();
  const { HelpSheetScreen } = await import("./HelpSheet.tsx");
  const view = lib.render(lib.createElement(HelpSheetScreen, { vm, ...props }));
  const show = (next: HelpSheetVm) =>
    view.rerender(lib.createElement(HelpSheetScreen, { vm: next, ...props }));
  return {
    ...view,
    show,
    fireEvent: lib.fireEvent,
    body: lib.within(document.body),
  };
}

test("the sheet shows the topic's title and its steps in order, numbered, over the brief", async () => {
  const { body } = await drawScreen(board);
  const dialog = body.getByRole("dialog");
  assert.equal(dialog.querySelector("h2")?.textContent, "Reading a call brief");
  const steps = [...dialog.querySelectorAll("ol > li")].map(
    (li) => li.textContent,
  );
  assert.deepEqual(steps, [
    "1The tag at the topWhy this business needs a person now.",
    "2What to sayThree points written for this owner. Use your own words.",
    "3If she pays, you earnYour share, every month she stays.",
  ]);
  // The brief is the screen behind the sheet.
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Corner Bakery",
  );
});

test("the steps and title follow a new topic (nothing is seeded once)", async () => {
  const { body, show } = await drawScreen(board);
  show({
    ...board,
    help: {
      ...board.help,
      title: "Reading the call list",
      steps: [{ id: "a", title: "Tabs", text: "To call and Call backs." }],
    },
  });
  assert.equal(
    body.getByRole("dialog").querySelector("h2")?.textContent,
    "Reading the call list",
  );
  assert.equal(body.getByRole("dialog").querySelectorAll("ol > li").length, 1);
});

test("Close calls onClose once; the guide button is a link to the topic and calls onNavigate", async () => {
  let closed = 0;
  const seen: string[] = [];
  const { body, fireEvent } = await drawScreen(board, {
    onClose: () => closed++,
    onNavigate: (href, event) => {
      seen.push(href);
      event.preventDefault();
    },
  });
  fireEvent.click(body.getByRole("button", { name: "Close" }));
  assert.equal(closed, 1);
  const guide = body.getByRole("link", { name: "Open the full guide" });
  assert.equal(guide.getAttribute("href"), "/guide/call-brief");
  fireEvent.click(guide);
  assert.deepEqual(seen, ["/guide/call-brief"]);
});

test("Close is always there, even before the screen is given a handler", async () => {
  const { body, fireEvent } = await drawScreen(board);
  fireEvent.click(body.getByRole("button", { name: "Close" }));
  assert.ok(body.getByRole("dialog"));
});

// The live sheet: any screen opens it from the help icon with the topic of that screen.
async function drawLive(
  topic: HelpTopicVm,
  open: boolean,
  onClose: () => void,
) {
  const lib = await testing();
  const { HelpSheet } = await import("./HelpSheet.tsx");
  const view = lib.render(
    lib.createElement(HelpSheet, { topic, open, onClose }),
  );
  const show = (nextTopic: HelpTopicVm, nextOpen: boolean) =>
    view.rerender(
      lib.createElement(HelpSheet, {
        topic: nextTopic,
        open: nextOpen,
        onClose,
      }),
    );
  return {
    ...view,
    show,
    fireEvent: lib.fireEvent,
    body: lib.within(document.body),
  };
}

test("live: nothing is drawn while closed, the topic's sheet opens as a dialog, and a topic change shows the new steps", async () => {
  const { body, show } = await drawLive(board.help, false, () => {});
  assert.equal(body.queryByRole("dialog"), null);
  show(board.help, true);
  assert.equal(
    body.getByRole("dialog").querySelector("h2")?.textContent,
    "Reading a call brief",
  );
  show({ ...board.help, title: "Reading the earn page", steps: [] }, true);
  assert.equal(
    body.getByRole("dialog").querySelector("h2")?.textContent,
    "Reading the earn page",
  );
});

test("live: Escape and Close both call onClose", async () => {
  let closed = 0;
  const { body, fireEvent } = await drawLive(board.help, true, () => closed++);
  fireEvent.keyDown(document, { key: "Escape" });
  assert.equal(closed, 1);
  fireEvent.click(body.getByRole("button", { name: "Close" }));
  assert.equal(closed, 2);
});
