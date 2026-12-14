// client/PreviewChange behaviour: Send waits for a kind and some words (and says so to a screen reader), the card and the
// words follow a new view model instead of being kept from the first one, the photo picker opens on one tap and refuses a
// pick that takes the total above the limit with the field error state, and Send hands over exactly what is on screen. The
// pixels and exact copy are checked by `pnpm -C portals/client test:screens` (visual entry client/PreviewChange).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import type { ChangeRequest, PreviewChangeVm } from "./PreviewChange.vm.ts";

const fixture: PreviewChangeVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/client/PreviewChange.json",
    ),
    "utf8",
  ),
);
const vmWith = (patch: Partial<PreviewChangeVm>): PreviewChangeVm => ({
  ...fixture,
  ...patch,
});

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

before(() => {
  Object.assign(globalThis, {
    document: dom.window.document,
    window: dom.window,
    HTMLElement: dom.window.HTMLElement,
    HTMLInputElement: dom.window.HTMLInputElement,
    Node: dom.window.Node,
    IS_REACT_ACT_ENVIRONMENT: true,
  });
});

afterEach(async () => {
  const { cleanup } = await import("@testing-library/react");
  cleanup();
});

after(() => dom.window.close());

async function draw(
  vm: PreviewChangeVm,
  onBack?: (event: { type: string; preventDefault(): void }) => void,
) {
  const { createElement } = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const { PreviewChangeScreen } = await import("./PreviewChange.tsx");
  const sent: ChangeRequest[] = [];
  const onSend = (request: ChangeRequest) => sent.push(request);
  const view = render(
    createElement(PreviewChangeScreen, { vm, onSend, onBack }),
  );
  // `show` hands the same screen a new view model, as the app does when the data changes.
  const show = (next: PreviewChangeVm) =>
    view.rerender(
      createElement(PreviewChangeScreen, { vm: next, onSend, onBack }),
    );
  const body = within(document.body);
  const send = () => body.getByRole("button", { name: "Send" });
  const words = () =>
    body.getByRole("textbox", {
      name: "Tell us in your own words",
    }) as HTMLTextAreaElement;
  const picker = () =>
    document.querySelector('input[type="file"]') as HTMLInputElement;
  const pick = (...names: string[]) => {
    const files = names.map(
      (name) => new dom.window.File(["x"], name, { type: "image/jpeg" }),
    );
    fireEvent.change(picker(), { target: { files } });
    return files;
  };
  return { ...view, show, sent, fireEvent, body, send, words, picker, pick };
}

test("the three kinds are cards, the first is picked from the view model, the words box has its label", async () => {
  const { body, words } = await draw(fixture);
  const cards = ["The website", "The posts", "My business details"].map(
    (name) => body.getByRole("button", { name }),
  );
  assert.deepEqual(
    cards.map((card) => card.getAttribute("aria-pressed")),
    ["true", "false", "false"],
  );
  assert.ok(body.getByRole("group", { name: "What should change?" }));
  assert.equal(
    words().placeholder,
    "For example: use my own photos, change the prices",
  );
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Change something",
  );
});

test("Send is disabled until a kind is chosen AND the words have 1 or more characters", async () => {
  const { body, send, words, fireEvent, sent } = await draw(
    vmWith({ kind: null }),
  );
  // nothing: no kind, no words
  assert.equal(send().getAttribute("aria-disabled"), "true");
  // a kind, no words
  fireEvent.click(body.getByRole("button", { name: "The posts" }));
  assert.equal(send().getAttribute("aria-disabled"), "true");
  // words, and a kind: ready
  fireEvent.change(words(), { target: { value: "Use my own photos" } });
  assert.equal(send().getAttribute("aria-disabled"), null);
  fireEvent.click(send());
  assert.deepEqual(sent, [
    { kind: "posts", text: "Use my own photos", photos: [] },
  ]);
});

test("words with no kind keep Send disabled, and a click on it sends nothing", async () => {
  const { send, words, fireEvent, sent } = await draw(vmWith({ kind: null }));
  fireEvent.change(words(), { target: { value: "Change the prices" } });
  assert.equal(send().getAttribute("aria-disabled"), "true");
  fireEvent.click(send());
  assert.deepEqual(sent, []);
});

test("a kind with empty or blank words keeps Send disabled (the board's own state), and a click sends nothing", async () => {
  const { send, words, fireEvent, sent } = await draw(fixture);
  assert.equal(send().getAttribute("aria-disabled"), "true");
  fireEvent.click(send());
  fireEvent.change(words(), { target: { value: "   \n " } });
  assert.equal(send().getAttribute("aria-disabled"), "true");
  fireEvent.click(send());
  assert.deepEqual(sent, []);
});

test("Send hands over the picked kind and the trimmed words", async () => {
  const { body, send, words, fireEvent, sent } = await draw(fixture);
  fireEvent.click(body.getByRole("button", { name: "My business details" }));
  fireEvent.change(words(), { target: { value: "  New phone number  " } });
  fireEvent.click(send());
  assert.deepEqual(sent, [
    { kind: "details", text: "New phone number", photos: [] },
  ]);
});

test("picking the card that is picked keeps it picked (one of three, never none)", async () => {
  const { body, fireEvent } = await draw(fixture);
  fireEvent.click(body.getByRole("button", { name: "The website" }));
  assert.equal(
    body
      .getByRole("button", { name: "The website" })
      .getAttribute("aria-pressed"),
    "true",
  );
});

test("a new view model replaces what the owner picked and typed (nothing is seeded once)", async () => {
  const { body, show, words, fireEvent } = await draw(fixture);
  fireEvent.click(body.getByRole("button", { name: "The posts" }));
  fireEvent.change(words(), { target: { value: "my words" } });
  assert.equal(
    body
      .getByRole("button", { name: "The posts" })
      .getAttribute("aria-pressed"),
    "true",
  );
  // the same view model again: what the owner did stays
  show({ ...fixture });
  assert.equal(
    body
      .getByRole("button", { name: "The posts" })
      .getAttribute("aria-pressed"),
    "true",
  );
  assert.equal(words().value, "my words");
  // a different kind and words from the host win
  show(vmWith({ kind: "details", text: "From the host" }));
  assert.equal(
    body
      .getByRole("button", { name: "My business details" })
      .getAttribute("aria-pressed"),
    "true",
  );
  assert.equal(
    body
      .getByRole("button", { name: "The posts" })
      .getAttribute("aria-pressed"),
    "false",
  );
  assert.equal(words().value, "From the host");
});

test("words over the limit show the field error and keep Send disabled", async () => {
  const { body, send, words, fireEvent, sent } = await draw(
    vmWith({ maxText: 10 }),
  );
  fireEvent.change(words(), { target: { value: "a".repeat(11) } });
  assert.ok(body.getByText("Please keep it to 10 characters or fewer."));
  assert.equal(words().getAttribute("aria-invalid"), "true");
  assert.equal(send().getAttribute("aria-disabled"), "true");
  fireEvent.click(send());
  assert.deepEqual(sent, []);
  fireEvent.change(words(), { target: { value: "a".repeat(10) } });
  assert.equal(
    body.queryByText("Please keep it to 10 characters or fewer."),
    null,
  );
  assert.equal(send().getAttribute("aria-disabled"), null);
});

test("Add photos opens the picker with one tap, and the picker takes images, several at once", async () => {
  const { body, fireEvent, picker } = await draw(fixture);
  const input = picker();
  assert.equal(input.getAttribute("accept"), "image/*");
  assert.equal(input.multiple, true);
  let opened = 0;
  input.addEventListener("click", () => {
    opened += 1;
  });
  fireEvent.click(body.getByRole("button", { name: "Add photos" }));
  assert.equal(opened, 1);
});

test("photos are counted, sent with the request, and can be removed", async () => {
  const { body, send, words, fireEvent, sent, pick } = await draw(fixture);
  const files = pick("a.jpg", "b.jpg");
  assert.ok(body.getByText("2 photos added"));
  const more = pick("c.jpg");
  assert.ok(body.getByText("3 photos added"));
  fireEvent.change(words(), { target: { value: "Use these" } });
  fireEvent.click(send());
  assert.equal(sent.length, 1);
  assert.deepEqual(sent[0]?.photos, [...files, ...more]);
  fireEvent.click(body.getByRole("button", { name: "Remove photos" }));
  assert.equal(body.queryByText("3 photos added"), null);
  fireEvent.click(send());
  assert.deepEqual(sent[1]?.photos, []);
});

test("one photo reads '1 photo added'", async () => {
  const { body, pick } = await draw(fixture);
  pick("a.jpg");
  assert.ok(body.getByText("1 photo added"));
});

test("six photos are fine, a pick that takes the total above 6 is refused with the field error and adds none of them", async () => {
  const { body, pick } = await draw(fixture);
  pick("1.jpg", "2.jpg", "3.jpg", "4.jpg", "5.jpg", "6.jpg");
  assert.ok(body.getByText("6 photos added"));
  assert.equal(body.queryByRole("alert"), null);
  pick("7.jpg");
  assert.equal(
    body.getByRole("alert").textContent,
    "You can add up to 6 photos.",
  );
  assert.ok(
    body.getByText("6 photos added"),
    "the refused photo was not added",
  );
});

test("seven photos in one pick are refused whole, and a later pick that fits clears the error", async () => {
  const { body, pick } = await draw(fixture);
  pick("1.jpg", "2.jpg", "3.jpg", "4.jpg", "5.jpg", "6.jpg", "7.jpg");
  assert.equal(
    body.getByRole("alert").textContent,
    "You can add up to 6 photos.",
  );
  assert.equal(body.queryByText(/photos added/), null);
  pick("a.jpg");
  assert.equal(body.queryByRole("alert"), null);
  assert.ok(body.getByText("1 photo added"));
});

test("the limit is the view model's, not a number kept in the screen", async () => {
  const { body, pick } = await draw(vmWith({ maxPhotos: 2 }));
  pick("1.jpg", "2.jpg", "3.jpg");
  assert.equal(
    body.getByRole("alert").textContent,
    "You can add up to 2 photos.",
  );
});

test("while sending, Send is busy and does not send again", async () => {
  const { body, words, fireEvent, sent } = await draw(
    vmWith({ sending: true, text: "Fix it" }),
  );
  const send = body.getByRole("button", { name: "Send" });
  assert.equal(send.getAttribute("aria-busy"), "true");
  fireEvent.click(send);
  assert.deepEqual(sent, []);
  assert.equal(words().value, "Fix it");
});

test("the back arrow is a link to vm.backHref and a click calls onBack once", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await draw(fixture, (event) => {
    seen.push(event.type);
    event.preventDefault();
  });
  const arrow = body.getByRole("link", { name: "Back" });
  assert.equal(arrow.getAttribute("href"), "/preview");
  fireEvent.click(arrow);
  assert.deepEqual(seen, ["click"]);
});
