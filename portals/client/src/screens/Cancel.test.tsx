// client/Cancel behaviour: the three choices, what Continue does for each, the confirm sheet before anything comes down
// (gap G2), and a pick that gives way to a new view model. The pixels and copy: test:screens (client/Cancel).
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, setupDom } from "../../tests/unit/screen-dom.ts";
import type { CancelVm } from "./Cancel.vm.ts";

const vm = fixture<CancelVm>("Cancel");
setupDom();

async function open(props: Record<string, unknown> = {}, v: CancelVm = vm) {
  const { CancelScreen } = await import("./Cancel.tsx");
  const view = await draw(CancelScreen, { vm: v, ...props });
  return {
    ...view,
    show: (next: CancelVm) => view.show({ vm: next, ...props } as never),
  };
}

const pressed = () =>
  [...document.querySelectorAll("button[aria-pressed]")].map((b) =>
    b.getAttribute("aria-pressed"),
  );

test("cancel_choices: the three choices with their words, the price and the note", async () => {
  const { body } = await open();
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Before you go",
  );
  const keep = body.getByRole("button", { name: /Keep my plan/ });
  assert.ok(keep.textContent?.includes("Nothing changes"));
  const buy = body.getByRole("button", { name: /Buy my website/ });
  assert.ok(buy.textContent?.includes("Once off. It is yours to keep."));
  assert.ok(buy.textContent?.includes("R5,000"));
  const cancel = body.getByRole("button", { name: /Cancel and take it down/ });
  assert.ok(cancel.textContent?.includes("No more payments"));
  assert.ok(body.getByText("Your website address is always yours."));
  assert.ok(body.getByRole("button", { name: "Continue" }));
  assert.ok(body.getByRole("link", { name: "Talk to us first" }));
  assert.deepEqual(pressed(), ["true", "false", "false"]);
});

test("a press picks that choice and reports it", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await open({
    onChoose: (c: string) => seen.push(c),
  });
  fireEvent.click(body.getByRole("button", { name: /Buy my website/ }));
  assert.deepEqual(pressed(), ["false", "true", "false"]);
  fireEvent.click(
    body.getByRole("button", { name: /Cancel and take it down/ }),
  );
  assert.deepEqual(pressed(), ["false", "false", "true"]);
  assert.deepEqual(seen, ["buy", "cancel"]);
});

test("Continue passes Keep and Buy on at once", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await open({
    onContinue: (c: string) => seen.push(c),
  });
  fireEvent.click(body.getByRole("button", { name: "Continue" }));
  fireEvent.click(body.getByRole("button", { name: /Buy my website/ }));
  fireEvent.click(body.getByRole("button", { name: "Continue" }));
  assert.deepEqual(seen, ["keep", "buy"]);
  assert.ok(body.queryByRole("dialog") === null);
});

test("Cancel and take it down opens the confirm with the end date; nothing is sent until the owner says yes", async () => {
  const seen: string[] = [];
  const { body, fireEvent, within } = await open({
    onContinue: (c: string) => seen.push(c),
  });
  fireEvent.click(
    body.getByRole("button", { name: /Cancel and take it down/ }),
  );
  fireEvent.click(body.getByRole("button", { name: "Continue" }));
  const dialog = await body.findByRole("dialog");
  assert.ok(dialog.textContent?.includes("Take your website down?"));
  assert.ok(dialog.textContent?.includes("comes down on 25 December"));
  assert.ok(
    dialog.textContent?.includes("Your website address is always yours."),
  );
  assert.deepEqual(seen, []);
  fireEvent.click(
    within(dialog).getByRole("button", {
      name: "Yes, cancel and take it down",
    }),
  );
  assert.deepEqual(seen, ["cancel"]);
  assert.ok(body.queryByRole("dialog") === null);
});

test("Keep my plan in the confirm closes it and sends nothing; Escape closes it too", async () => {
  const seen: string[] = [];
  const { body, fireEvent, within } = await open({
    onContinue: (c: string) => seen.push(c),
  });
  fireEvent.click(
    body.getByRole("button", { name: /Cancel and take it down/ }),
  );
  fireEvent.click(body.getByRole("button", { name: "Continue" }));
  const dialog = await body.findByRole("dialog");
  fireEvent.click(within(dialog).getByRole("button", { name: "Keep my plan" }));
  assert.ok(body.queryByRole("dialog") === null);
  fireEvent.click(body.getByRole("button", { name: "Continue" }));
  await body.findByRole("dialog");
  fireEvent.keyDown(document, { key: "Escape" });
  assert.ok(body.queryByRole("dialog") === null);
  assert.deepEqual(seen, []);
});

test("the end date and the price follow a new view model, and a new choice wins over an older pick", async () => {
  const { body, fireEvent, show } = await open();
  fireEvent.click(body.getByRole("button", { name: /Buy my website/ }));
  show({
    ...vm,
    choice: "cancel",
    endDateLabel: "25 January",
    buyPriceCents: 650000,
  });
  assert.deepEqual(pressed(), ["false", "false", "true"]);
  assert.ok(body.getByText("R6,500"));
  fireEvent.click(body.getByRole("button", { name: "Continue" }));
  const dialog = await body.findByRole("dialog");
  assert.ok(dialog.textContent?.includes("comes down on 25 January"));
});

test("the back arrow and Talk to us first are links that call their handlers", async () => {
  const seen: string[] = [];
  const stop = (name: string) => (event: { preventDefault(): void }) => {
    seen.push(name);
    event.preventDefault();
  };
  const { body, fireEvent } = await open({
    onBack: stop("back"),
    onTalk: stop("talk"),
  });
  fireEvent.click(body.getByRole("link", { name: "Back" }));
  fireEvent.click(body.getByRole("link", { name: "Talk to us first" }));
  assert.deepEqual(seen, ["back", "talk"]);
});
