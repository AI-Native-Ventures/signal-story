// entrepreneur/Result behaviour: Save waits for a choice, a change request needs a note of 3 or more characters, what is
// posted, and the form starts over for another call. The pixels and the exact copy are checked by
// `pnpm -C portals/entrepreneur test:screens` (visual entry entrepreneur/Result).
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { domPage, fixture, testing } from "../../tests/unit/callDom.ts";
import {
  NOTE_MIN,
  type ResultPayload,
  type ResultVm,
  canSave,
  payloadFor,
} from "./Result.vm.ts";

const board = fixture<ResultVm>("Result");
const vmWith = (patch: Partial<ResultVm>): ResultVm => ({ ...board, ...patch });
/** A fresh form: nothing picked, nothing typed. */
const blank = vmWith({ selected: null, note: "" });

const page = domPage();
before(() => page.install());
afterEach(() => page.cleanup());
after(() => page.close());

type Props = {
  onSave?: (payload: ResultPayload) => void;
  saving?: boolean;
  failed?: boolean;
  onNavigate?: (href: string, event: { preventDefault(): void }) => void;
};

async function draw(vm: ResultVm, props: Props = {}) {
  const lib = await testing();
  const { ResultScreen } = await import("./Result.tsx");
  const view = lib.render(lib.createElement(ResultScreen, { vm, ...props }));
  const show = (next: ResultVm, nextProps: Props = props) =>
    view.rerender(lib.createElement(ResultScreen, { vm: next, ...nextProps }));
  return {
    ...view,
    show,
    fireEvent: lib.fireEvent,
    act: lib.act,
    body: lib.within(document.body),
  };
}

const saveButton = (body: Awaited<ReturnType<typeof draw>>["body"]) =>
  body.getByRole("button", { name: "Save" });

test("the board: five choices with their lines, the change request picked, its note filled and Save ready", async () => {
  const { body } = await draw(board);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "How did it go?",
  );
  assert.ok(body.getByText("Corner Bakery"));
  assert.equal(document.querySelectorAll("button[aria-pressed]").length, 5);
  assert.ok(body.getByText("I sent the link to start"));
  assert.ok(body.getByText("Pick a day and time"));
  assert.ok(body.getByText("We stop messaging her"));
  assert.equal(
    body
      .getByRole("button", { name: /She wants a change first/ })
      .getAttribute("aria-pressed"),
    "true",
  );
  assert.equal(
    (body.getByLabelText("What does she want changed?") as HTMLInputElement)
      .value,
    "Her prices are old. New list coming on WhatsApp.",
  );
  assert.equal(saveButton(body).getAttribute("aria-disabled"), null);
});

test("Save is disabled until a choice is made, then posts that choice once per tap", async () => {
  const posted: ResultPayload[] = [];
  const { body, fireEvent } = await draw(blank, {
    onSave: (p) => posted.push(p),
  });
  assert.equal(saveButton(body).getAttribute("aria-disabled"), "true");
  fireEvent.click(saveButton(body));
  assert.deepEqual(posted, [], "no choice, no post");
  fireEvent.click(body.getByRole("button", { name: /She will pay/ }));
  assert.equal(saveButton(body).getAttribute("aria-disabled"), null);
  fireEvent.click(saveButton(body));
  assert.deepEqual(posted, [{ result: "will_pay" }]);
});

test("Save: two taps in the same batch post only once", async () => {
  const posted: ResultPayload[] = [];
  const { body, fireEvent, act } = await draw(blank, {
    onSave: (p) => posted.push(p),
  });
  fireEvent.click(body.getByRole("button", { name: /She will pay/ }));
  const button = saveButton(body);
  await act(async () => {
    fireEvent.click(button);
    fireEvent.click(button);
  });
  assert.deepEqual(posted, [{ result: "will_pay" }]);
});

test("wants_change needs a note of 3 or more characters, and the note posts trimmed", async () => {
  const posted: ResultPayload[] = [];
  const { body, fireEvent } = await draw(blank, {
    onSave: (p) => posted.push(p),
  });
  fireEvent.click(
    body.getByRole("button", { name: /She wants a change first/ }),
  );
  const note = body.getByLabelText("What does she want changed?");
  assert.equal(
    saveButton(body).getAttribute("aria-disabled"),
    "true",
    "no note yet",
  );
  fireEvent.change(note, { target: { value: "ab" } });
  assert.equal(
    saveButton(body).getAttribute("aria-disabled"),
    "true",
    "2 characters",
  );
  fireEvent.change(note, { target: { value: " a  " } });
  assert.equal(
    saveButton(body).getAttribute("aria-disabled"),
    "true",
    "spaces do not count",
  );
  fireEvent.change(note, { target: { value: "  New prices  " } });
  assert.equal(saveButton(body).getAttribute("aria-disabled"), null);
  fireEvent.click(saveButton(body));
  assert.deepEqual(posted, [{ result: "wants_change", note: "New prices" }]);
});

test("the note belongs to wants_change: another choice hides it and posts without it", async () => {
  const posted: ResultPayload[] = [];
  const { body, fireEvent } = await draw(board, {
    onSave: (p) => posted.push(p),
  });
  fireEvent.click(body.getByRole("button", { name: /Not interested/ }));
  assert.equal(body.queryByLabelText("What does she want changed?"), null);
  fireEvent.click(saveButton(body));
  assert.deepEqual(posted, [{ result: "not_interested" }]);
});

test("No answer says which try this is, and follows the view model", async () => {
  const { body, show } = await draw(board);
  assert.ok(body.getByText("Try 1 of 3"));
  show(vmWith({ triesUsed: 3 }));
  assert.ok(body.getByText("Try 3 of 3"));
  assert.equal(body.queryByText("Try 1 of 3"), null);
});

test("call back posts the choice alone: the time is picked on the next page", async () => {
  const posted: ResultPayload[] = [];
  const { body, fireEvent } = await draw(blank, {
    onSave: (p) => posted.push(p),
  });
  fireEvent.click(body.getByRole("button", { name: /Call back later/ }));
  fireEvent.click(saveButton(body));
  assert.deepEqual(posted, [{ result: "call_back" }]);
});

test("a different call starts the form over; the same call keeps what was typed", async () => {
  const { body, show, fireEvent } = await draw(blank);
  fireEvent.click(
    body.getByRole("button", { name: /She wants a change first/ }),
  );
  fireEvent.change(body.getByLabelText("What does she want changed?"), {
    target: { value: "Old list" },
  });
  show(blank);
  assert.equal(
    (body.getByLabelText("What does she want changed?") as HTMLInputElement)
      .value,
    "Old list",
  );
  show(
    vmWith({
      callId: "c-99",
      business: "Bheki Auto Electric",
      selected: null,
      note: "",
    }),
  );
  assert.equal(
    body.queryByLabelText("What does she want changed?"),
    null,
    "the last call's choice is gone",
  );
  assert.ok(body.getByText("Bheki Auto Electric"));
  assert.equal(saveButton(body).getAttribute("aria-disabled"), "true");
});

test("while saving the button ignores taps; a failed save says so and keeps the form", async () => {
  const posted: ResultPayload[] = [];
  const { body, show, fireEvent } = await draw(board, {
    onSave: (p) => posted.push(p),
    saving: true,
  });
  fireEvent.click(saveButton(body));
  assert.equal(posted.length, 0);
  assert.equal(saveButton(body).getAttribute("aria-busy"), "true");
  show(board, { onSave: (p) => posted.push(p), failed: true });
  assert.ok(body.getByText(/could not save that/));
  assert.equal(
    (body.getByLabelText("What does she want changed?") as HTMLInputElement)
      .value,
    "Her prices are old. New list coming on WhatsApp.",
  );
});

test("the back arrow, alerts and account call onNavigate with their address", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await draw(board, {
    onNavigate: (href, event) => {
      seen.push(href);
      event.preventDefault();
    },
  });
  fireEvent.click(body.getByRole("link", { name: "Back" }));
  fireEvent.click(body.getByRole("link", { name: "My account" }));
  assert.deepEqual(seen, ["/calls/c-41", "/me"]);
});

test("canSave and payloadFor: the rule on its own", () => {
  assert.equal(NOTE_MIN, 3);
  assert.equal(canSave(null, "a long note"), false);
  assert.equal(canSave("will_pay", ""), true);
  assert.equal(canSave("wants_change", "ab"), false);
  assert.equal(canSave("wants_change", "abc"), true);
  assert.deepEqual(payloadFor("wants_change", " abc "), {
    result: "wants_change",
    note: "abc",
  });
  assert.deepEqual(payloadFor("no_answer", "typed then changed my mind"), {
    result: "no_answer",
  });
  assert.equal(payloadFor("wants_change", "ab"), null);
});
