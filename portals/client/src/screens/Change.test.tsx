// client/Change behaviour: the four topics map to their server names, Send is blocked until a choice and words exist,
// a change about a post carries the post, and the form follows the view model. The pixels and the exact copy are
// checked by `pnpm -C portals/client test:screens` (visual entry client/Change).
import assert from "node:assert/strict";
import { test } from "node:test";
import { fixtureOf, setupDom } from "../../tests/unit/dom-p4.ts";
import {
  CHANGE_TOPICS,
  type ChangeSend,
  type ChangeVm,
  canSendChange,
} from "./Change.vm.ts";

setupDom();
const fixture = fixtureOf<ChangeVm>("Change");

async function draw(vm: ChangeVm, sent?: ChangeSend[]) {
  const { createElement } = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const { ChangeScreen } = await import("./Change.tsx");
  const props = (next: ChangeVm) => ({
    vm: next,
    onSend: (send: ChangeSend) => sent?.push(send),
  });
  const view = render(createElement(ChangeScreen, props(vm)));
  const show = (next: ChangeVm) =>
    view.rerender(createElement(ChangeScreen, props(next)));
  const body = within(document.body);
  const words = () => body.getByLabelText("Tell us in your own words");
  const send = () => body.getByRole("button", { name: "Send" });
  const card = (name: string) => body.getByRole("button", { name });
  return { ...view, show, fireEvent, body, words, send, card };
}

test("a topic this build does not know is refused, never drawn as another card", async () => {
  const { topicText } = await import("./Change.tsx");
  assert.throws(() => topicText("bogus" as never), /unknown topic: bogus/);
});

test("the screen words: title, the question, four cards, the label and the placeholder", async () => {
  const { body, words } = await draw(fixture);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Ask for a change",
  );
  assert.ok(body.getByRole("group", { name: "What should change?" }));
  for (const name of [
    "Wording or prices",
    "Photos",
    "Opening hours or contact details",
    "Something else",
  ]) {
    assert.ok(body.getByRole("button", { name }), name);
  }
  assert.equal(
    words().getAttribute("placeholder"),
    "For example: the solo plate is now R105",
  );
  assert.equal(
    body.getByRole("link", { name: "Back" }).getAttribute("href"),
    "/",
  );
});

test("change_choices: each card sends its own topic name", async () => {
  const sent: ChangeSend[] = [];
  const { fireEvent, words, send, card } = await draw(fixture, sent);
  fireEvent.change(words(), { target: { value: "Please change it" } });
  const expected: [string, string][] = [
    ["Wording or prices", "wording_prices"],
    ["Photos", "photos"],
    ["Opening hours or contact details", "hours_contact"],
    ["Something else", "other"],
  ];
  for (const [label, topic] of expected) {
    fireEvent.click(card(label));
    assert.equal(card(label).getAttribute("aria-pressed"), "true", label);
    fireEvent.click(send());
    assert.deepEqual(sent.at(-1), { topic, body: "Please change it" }, label);
  }
  assert.equal(sent.length, 4);
  assert.deepEqual(
    expected.map(([, topic]) => topic),
    [...CHANGE_TOPICS],
  );
});

test("only one card is chosen at a time", async () => {
  const { fireEvent, card } = await draw(fixture);
  assert.equal(card("Wording or prices").getAttribute("aria-pressed"), "true");
  fireEvent.click(card("Photos"));
  assert.equal(card("Wording or prices").getAttribute("aria-pressed"), "false");
  assert.equal(card("Photos").getAttribute("aria-pressed"), "true");
});

test("Send is blocked until a card is chosen and words exist", async () => {
  const sent: ChangeSend[] = [];
  const { fireEvent, words, send, card } = await draw(
    { ...fixture, topic: null },
    sent,
  );
  assert.equal(
    send().getAttribute("aria-disabled"),
    "true",
    "nothing chosen, nothing typed",
  );
  fireEvent.change(words(), { target: { value: "Words but no card" } });
  assert.equal(
    send().getAttribute("aria-disabled"),
    "true",
    "words without a card",
  );
  fireEvent.click(send());
  assert.deepEqual(sent, []);
  fireEvent.click(card("Photos"));
  assert.equal(send().getAttribute("aria-disabled"), null, "a card and words");
  fireEvent.change(words(), { target: { value: "   " } });
  assert.equal(
    send().getAttribute("aria-disabled"),
    "true",
    "a card but only spaces",
  );
  fireEvent.click(send());
  assert.deepEqual(sent, []);
  fireEvent.change(words(), { target: { value: "  The sign is wrong  " } });
  fireEvent.click(send());
  assert.deepEqual(sent, [{ topic: "photos", body: "The sign is wrong" }]);
});

test("the board's start: Wording or prices is chosen and Send waits for words", async () => {
  const { send, card } = await draw(fixture);
  assert.equal(card("Wording or prices").getAttribute("aria-pressed"), "true");
  assert.equal(send().getAttribute("aria-disabled"), "true");
});

test("a change about a post carries the post: /change?post=p2 reaches Send as postId", async () => {
  const sent: ChangeSend[] = [];
  const { fireEvent, words, send } = await draw(
    { ...fixture, postId: "p2" },
    sent,
  );
  fireEvent.change(words(), { target: { value: "The price is wrong" } });
  fireEvent.click(send());
  assert.deepEqual(sent, [
    { topic: "wording_prices", body: "The price is wrong", postId: "p2" },
  ]);
});

test("the form follows the view model: a new topic or new words replace the form, other changes keep what was typed", async () => {
  const { show, fireEvent, words, card, send } = await draw(fixture);
  fireEvent.change(words(), { target: { value: "Typed by the owner" } });
  fireEvent.click(card("Something else"));
  show({ ...fixture, sending: true });
  assert.equal(
    (words() as HTMLTextAreaElement).value,
    "Typed by the owner",
    "a send in flight does not wipe the form",
  );
  assert.equal(card("Something else").getAttribute("aria-pressed"), "true");
  show({ ...fixture, topic: "hours_contact", body: "Open until 17:00" });
  assert.equal(
    card("Opening hours or contact details").getAttribute("aria-pressed"),
    "true",
  );
  assert.equal(card("Something else").getAttribute("aria-pressed"), "false");
  assert.equal((words() as HTMLTextAreaElement).value, "Open until 17:00");
  assert.equal(send().getAttribute("aria-disabled"), null);
});

test("while sending, Send is busy and does nothing; after a failure it says so and Send works again", async () => {
  const sent: ChangeSend[] = [];
  const { show, fireEvent, send } = await draw(
    { ...fixture, body: "Fix the hours", sending: true },
    sent,
  );
  assert.equal(send().getAttribute("aria-busy"), "true");
  fireEvent.click(send());
  assert.deepEqual(sent, []);
  show({ ...fixture, body: "Fix the hours", sending: false, sendFailed: true });
  assert.ok(
    document.body.textContent?.includes("We could not send that. Try again."),
  );
  fireEvent.click(send());
  assert.deepEqual(sent, [{ topic: "wording_prices", body: "Fix the hours" }]);
});

test("canSendChange needs both a topic and words", () => {
  assert.equal(canSendChange(null, "words"), false);
  assert.equal(canSendChange("other", ""), false);
  assert.equal(canSendChange("other", " \n "), false);
  assert.equal(canSendChange("other", "words"), true);
});
