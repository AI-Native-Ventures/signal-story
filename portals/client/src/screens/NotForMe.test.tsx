// client/NotForMe behaviour: the four reasons are cards, one or none can be picked, Send hands over the picked reason (and
// a plain {} when there is none), the pick follows a new view model, and both ways back are links to vm.backHref. The pixels
// and exact copy are checked by `pnpm -C portals/client test:screens` (visual entry client/NotForMe).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import type { NotForMeRequest, NotForMeVm } from "./NotForMe.vm.ts";

const fixture: NotForMeVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/client/NotForMe.json",
    ),
    "utf8",
  ),
);
const vmWith = (patch: Partial<NotForMeVm>): NotForMeVm => ({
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
  vm: NotForMeVm,
  onBack?: (event: { type: string; preventDefault(): void }) => void,
) {
  const { createElement } = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const { NotForMeScreen } = await import("./NotForMe.tsx");
  const sent: NotForMeRequest[] = [];
  const onSend = (request: NotForMeRequest) => sent.push(request);
  const view = render(createElement(NotForMeScreen, { vm, onSend, onBack }));
  // `show` hands the same screen a new view model, as the app does when the data changes.
  const show = (next: NotForMeVm) =>
    view.rerender(createElement(NotForMeScreen, { vm: next, onSend, onBack }));
  const body = within(document.body);
  const send = () =>
    body.getByRole("button", { name: "Send and stop the messages" });
  const pressed = () =>
    [
      "I already have a website",
      "It costs too much",
      "Not now, maybe later",
      "Something else",
    ].map((name) =>
      body.getByRole("button", { name }).getAttribute("aria-pressed"),
    );
  return { ...view, show, sent, fireEvent, body, send, pressed };
}

test("four reasons as cards, the one in the view model picked, and no tab bar", async () => {
  const { body, pressed, container } = await draw(fixture);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Not for you?",
  );
  assert.deepEqual(pressed(), ["true", "false", "false", "false"]);
  assert.equal(
    container.querySelector("nav"),
    null,
    "the owner has no account yet, so there is no tab bar",
  );
});

test("Send hands over { reason } with the chosen key, for each of the four", async () => {
  const { body, send, fireEvent, sent } = await draw(vmWith({ reason: null }));
  const choices: [string, string][] = [
    ["I already have a website", "has_website"],
    ["It costs too much", "too_expensive"],
    ["Not now, maybe later", "not_now"],
    ["Something else", "other"],
  ];
  for (const [name] of choices) {
    fireEvent.click(body.getByRole("button", { name }));
    fireEvent.click(send());
  }
  assert.deepEqual(
    sent,
    choices.map(([, reason]) => ({ reason })),
  );
});

test("the reason may be omitted: Send is ready with no choice and sends {}", async () => {
  const { send, fireEvent, sent, pressed } = await draw(
    vmWith({ reason: null }),
  );
  assert.deepEqual(pressed(), ["false", "false", "false", "false"]);
  assert.equal(send().getAttribute("aria-disabled"), null);
  fireEvent.click(send());
  assert.deepEqual(sent, [{}]);
  assert.equal("reason" in (sent[0] ?? {}), false);
});

test("picking the picked card takes the choice off, and Send then sends {}", async () => {
  const { body, send, fireEvent, sent, pressed } = await draw(fixture);
  fireEvent.click(
    body.getByRole("button", { name: "I already have a website" }),
  );
  assert.deepEqual(pressed(), ["false", "false", "false", "false"]);
  fireEvent.click(send());
  assert.deepEqual(sent, [{}]);
});

test("one choice at a time: picking another takes the first off", async () => {
  const { body, fireEvent, pressed } = await draw(fixture);
  fireEvent.click(body.getByRole("button", { name: "It costs too much" }));
  assert.deepEqual(pressed(), ["false", "true", "false", "false"]);
});

test("a new view model replaces what the owner picked, and the same one keeps it (nothing is seeded once)", async () => {
  const { body, show, fireEvent, pressed } = await draw(fixture);
  fireEvent.click(body.getByRole("button", { name: "Something else" }));
  show({ ...fixture });
  assert.deepEqual(pressed(), ["false", "false", "false", "true"]);
  show(vmWith({ reason: "not_now" }));
  assert.deepEqual(pressed(), ["false", "false", "true", "false"]);
  show(vmWith({ reason: null }));
  assert.deepEqual(pressed(), ["false", "false", "false", "false"]);
});

test("while sending, Send is busy and does not send again", async () => {
  const { send, fireEvent, sent } = await draw(vmWith({ sending: true }));
  assert.equal(send().getAttribute("aria-busy"), "true");
  fireEvent.click(send());
  assert.deepEqual(sent, []);
});

test("the arrow and Go back to my website are links to vm.backHref and call onBack with the click", async () => {
  const seen: string[] = [];
  const { body, fireEvent, show } = await draw(fixture, (event) => {
    seen.push(event.type);
    event.preventDefault();
  });
  assert.equal(
    body.getByRole("link", { name: "Back" }).getAttribute("href"),
    "/preview",
  );
  assert.equal(
    body
      .getByRole("link", { name: "Go back to my website" })
      .getAttribute("href"),
    "/preview",
  );
  fireEvent.click(body.getByRole("link", { name: "Back" }));
  fireEvent.click(body.getByRole("link", { name: "Go back to my website" }));
  assert.deepEqual(seen, ["click", "click"]);
  show(vmWith({ backHref: "/other" }));
  assert.equal(
    body
      .getByRole("link", { name: "Go back to my website" })
      .getAttribute("href"),
    "/other",
  );
});

test("the note says what happens, in the grey panel", async () => {
  const { body } = await draw(fixture);
  assert.ok(
    body.getByText(
      "We stop messaging you. You can still open this link if you change your mind.",
    ),
  );
});
