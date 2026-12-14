// entrepreneur/TrialFeedback behaviour: the four rows tick from the checks, no helpful row when the owner was not asked, the
// coach note only when there is one, the way on. The pixels and the exact copy are checked by
// `pnpm -C portals/entrepreneur test:screens` (visual entry entrepreneur/TrialFeedback).
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { domPage, fixture, testing } from "../../tests/unit/callDom.ts";
import {
  type TrialChecks,
  type TrialFeedbackVm,
  trialRows,
} from "./TrialFeedback.vm.ts";

const board = fixture<TrialFeedbackVm>("TrialFeedback");
const vmWith = (patch: Partial<TrialFeedbackVm>): TrialFeedbackVm => ({
  ...board,
  ...patch,
});
const checksWith = (patch: Partial<TrialChecks>): TrialChecks => ({
  ...board.checks,
  ...patch,
});

const page = domPage();
before(() => page.install());
afterEach(() => page.cleanup());
after(() => page.close());

type Props = {
  onNavigate?: (href: string, event: { preventDefault(): void }) => void;
};

async function draw(vm: TrialFeedbackVm, props: Props = {}) {
  const lib = await testing();
  const { TrialFeedbackScreen } = await import("./TrialFeedback.tsx");
  const view = lib.render(
    lib.createElement(TrialFeedbackScreen, { vm, ...props }),
  );
  const show = (next: TrialFeedbackVm) =>
    view.rerender(
      lib.createElement(TrialFeedbackScreen, { vm: next, ...props }),
    );
  return {
    ...view,
    show,
    fireEvent: lib.fireEvent,
    body: lib.within(document.body),
  };
}

const rowTexts = () =>
  [...document.querySelectorAll("main ul > li")].map((li) => li.textContent);

test("the board: three ticks and one warning with its detail, from the four checks", async () => {
  const { body } = await draw(board);
  assert.deepEqual(rowTexts(), [
    "You recorded it straight away",
    "She opened the link after your call",
    "She said the call was helpful",
    "She has not paid yetYou did not ask for the next step",
  ]);
  // A tick is a named image ("Done") and a warning has none: the words carry the meaning, the colour only backs it up.
  assert.equal(body.getAllByRole("img", { name: "Done" }).length, 3);
});

test("each row ticks from its own check", async () => {
  const { show } = await draw(board);
  show(
    vmWith({
      checks: {
        recordedWithin10Min: false,
        openedAfterCall: false,
        ownerSaidHelpful: false,
        paid: true,
      },
    }),
  );
  assert.deepEqual(rowTexts(), [
    "You recorded it lateRecord the call within 10 minutes",
    "She has not opened the linkAsk her to open it while you talk",
    "She said the call was not helpful",
    "She has paid",
  ]);
});

test("ownerSaidHelpful null shows no helpful row, and the other three stay", async () => {
  const { body } = await draw(
    vmWith({ checks: checksWith({ ownerSaidHelpful: null }) }),
  );
  assert.equal(rowTexts().length, 3);
  assert.equal(body.queryByText(/call was (not )?helpful/), null);
  assert.deepEqual(
    trialRows(checksWith({ ownerSaidHelpful: null })).map((r) => r.id),
    ["recorded", "opened", "paid"],
  );
  assert.deepEqual(
    trialRows(checksWith({ ownerSaidHelpful: false })).map((r) => [
      r.id,
      r.done,
    ]),
    [
      ["recorded", true],
      ["opened", true],
      ["helpful", false],
      ["paid", false],
    ],
  );
});

test("the coach note shows only when there is a note", async () => {
  const { body, show } = await draw(board);
  assert.ok(body.getByText("From Signal Story"));
  assert.ok(
    body.getByText(
      "Two good calls. Before you hang up, ask: shall I send you the link to start?",
    ),
  );
  show(vmWith({ note: null }));
  assert.equal(body.queryByText("From Signal Story"), null);
});

test("a blank coach note shows no note panel", async () => {
  const { body, show } = await draw(vmWith({ note: "" }));
  // ok() with a message, not equal() against null: on failure Node would format the jsdom element into the error,
  // which balloons (gigabytes, minutes) and kills the file instead of reporting this test.
  assert.ok(
    body.queryByText("From Signal Story") === null,
    "an empty note shows no coach panel",
  );
  show(vmWith({ note: "   " }));
  assert.ok(
    body.queryByText("From Signal Story") === null,
    "a spaces-only note shows no coach panel",
  );
});

test("the title, the outcome sentence and the next call follow the view model", async () => {
  const { body, show } = await draw(board);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Trial call 2 of 5",
  );
  assert.ok(body.getByText("Lebo Nails. She wants a change first."));
  assert.ok(body.getByText("Nandi P."));
  assert.equal(
    body.getByRole("link", { name: "Go to call 3" }).getAttribute("href"),
    "/trial/3",
  );
  show(vmWith({ n: 5, result: "no_answer", nextHref: "/trial" }));
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Trial call 5 of 5",
  );
  assert.ok(body.getByText("Lebo Nails. No answer."));
  assert.equal(body.queryByRole("link", { name: /Go to call/ }), null);
  assert.equal(
    body.getByRole("link", { name: "Back to my trial" }).getAttribute("href"),
    "/trial",
  );
});

test("the back arrow and the button call onNavigate with their address", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await draw(board, {
    onNavigate: (href, event) => {
      seen.push(href);
      event.preventDefault();
    },
  });
  fireEvent.click(body.getByRole("link", { name: "Back" }));
  fireEvent.click(body.getByRole("link", { name: "Go to call 3" }));
  assert.deepEqual(seen, ["/trial", "/trial/3"]);
});
