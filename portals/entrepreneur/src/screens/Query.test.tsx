// entrepreneur/Query: Send needs a step and 10 or more characters (spaces at the ends do not count), the three steps
// keep the board's words, and Send posts the step on screen with the words as typed, trimmed.
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, installDom } from "../../tests/unit/dom.ts";
import { QueryScreen } from "./Query.tsx";
import { type QuerySend, type QueryVm, canSendQuery } from "./Query.vm.ts";

installDom();
const vm = fixture<QueryVm>("Query");
const send = "Send to Signal Story";

const byLabel = (body: ReturnType<typeof Object>, label: string) =>
  (
    body as unknown as { getByLabelText: (t: string) => HTMLElement }
  ).getByLabelText(label);

test("the three steps read as the board writes them, and the view model's own pick starts picked", async () => {
  const { body } = await draw(QueryScreen, { vm });
  assert.ok(body.getByRole("button", { name: /I brought the business in/ }));
  assert.ok(body.getByRole("button", { name: /I got the yes to a preview/ }));
  assert.ok(body.getByRole("button", { name: /I got the payment/ }));
  assert.equal(
    body
      .getByRole("button", { name: /I got the yes to a preview/ })
      .getAttribute("aria-pressed"),
    "true",
  );
});

test("Send needs a step and 10 or more characters, counted without the ends", async () => {
  assert.equal(canSendQuery(null, "She said yes on my call"), false);
  assert.equal(canSendQuery("got_yes", "too short"), false);
  assert.equal(canSendQuery("got_yes", "  1234567890  "), true);
  const sent: QuerySend[] = [];
  const { body, fireEvent } = await draw(QueryScreen, {
    vm: { ...vm, step: null, text: "short" },
    onSend: (b) => sent.push(b),
  });
  const button = body.getByRole("button", { name: send });
  assert.equal(button.getAttribute("aria-disabled"), "true");
  fireEvent.click(button);
  assert.deepEqual(sent, []);
  fireEvent.click(body.getByRole("button", { name: /I got the payment/ }));
  fireEvent.change(byLabel(body, "What happened?"), {
    target: { value: "  She paid me on 2 December.  " },
  });
  assert.equal(button.getAttribute("aria-disabled") ?? undefined, undefined);
  fireEvent.click(button);
  assert.deepEqual(sent, [
    { step: "got_payment", text: "She paid me on 2 December." },
  ]);
});

test("a new view model is never ignored: its step and text show until she changes them", async () => {
  const { body, show } = await draw(QueryScreen, { vm });
  show({
    vm: { ...vm, step: "brought_in", text: "I brought her in on 1 December." },
  });
  assert.equal(
    body
      .getByRole("button", { name: /I brought the business in/ })
      .getAttribute("aria-pressed"),
    "true",
  );
  assert.equal(
    (byLabel(body, "What happened?") as HTMLInputElement).value,
    "I brought her in on 1 December.",
  );
});
