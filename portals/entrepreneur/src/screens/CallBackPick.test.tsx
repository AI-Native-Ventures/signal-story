// entrepreneur/CallBackPick behaviour: the day tiles count from the clock in Johannesburg, the hour that is gone cannot be
// picked, and what is saved is an ISO time in Africa/Johannesburg. The pixels and the exact copy are checked by
// `pnpm -C portals/entrepreneur test:screens` (visual entry entrepreneur/CallBackPick).
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { domPage, fixture, testing } from "../../tests/unit/callDom.ts";
import {
  type CallBackPayload,
  type CallBackPickVm,
  callBackAt,
  callBackPayload,
  dayTiles,
  hourGone,
  parseOtherDay,
} from "./CallBackPick.vm.ts";

const board = fixture<CallBackPickVm>("CallBackPick");
const vmWith = (patch: Partial<CallBackPickVm>): CallBackPickVm => ({
  ...board,
  ...patch,
});
/** A fresh form: nothing picked yet. */
const blank = vmWith({ day: null, hour: null, note: "", otherDay: "" });

const page = domPage();
before(() => page.install());
afterEach(() => page.cleanup());
after(() => page.close());

type Props = {
  onSave?: (payload: CallBackPayload) => void;
  saving?: boolean;
  failed?: boolean;
  onNavigate?: (href: string, event: { preventDefault(): void }) => void;
};

async function draw(vm: CallBackPickVm, props: Props = {}) {
  const lib = await testing();
  const { CallBackPickScreen } = await import("./CallBackPick.tsx");
  const view = lib.render(
    lib.createElement(CallBackPickScreen, { vm, ...props }),
  );
  const show = (next: CallBackPickVm, nextProps: Props = props) =>
    view.rerender(
      lib.createElement(CallBackPickScreen, { vm: next, ...nextProps }),
    );
  return {
    ...view,
    show,
    fireEvent: lib.fireEvent,
    act: lib.act,
    body: lib.within(document.body),
  };
}

type Body = Awaited<ReturnType<typeof draw>>["body"];
const save = (body: Body) =>
  body.getByRole("button", { name: "Save. Remind me on WhatsApp." });
const disabled = (body: Body) =>
  save(body).getAttribute("aria-disabled") === "true";
const day = (body: Body, name: RegExp) => body.getByRole("button", { name });
const hourPill = (body: Body, text: string) =>
  body.getByRole("button", { name: text });

test("the board: Today and the next three days, then Other; 14:00 and the note are filled", async () => {
  const { body } = await draw(board);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "When should you call back?",
  );
  assert.ok(body.getByText("Bheki Auto Electric"));
  const tiles = [...document.querySelectorAll("button.ss-day-tile")].map(
    (el) => el.textContent,
  );
  assert.deepEqual(tiles, ["Today8", "Wed9", "Thu10", "Fri11", "Other"]);
  assert.equal(day(body, /^Today/).getAttribute("aria-pressed"), "true");
  assert.equal(hourPill(body, "14:00").getAttribute("aria-pressed"), "true");
  assert.equal(
    (body.getByLabelText("Note for yourself") as HTMLInputElement).value,
    "He was with a customer. Asked for after lunch.",
  );
  assert.equal(document.querySelectorAll(".ss-choice-pill").length, 8);
});

test("dayTiles counts from the clock in Johannesburg, not in UTC", () => {
  // 23:30 UTC on 8 December is 01:30 on 9 December in Johannesburg.
  const tiles = dayTiles("2026-12-08T23:30:00Z");
  assert.deepEqual(
    tiles.map((t) => [t.offset, t.weekday, t.date]),
    [
      [0, "Wed", 9],
      [1, "Thu", 10],
      [2, "Fri", 11],
      [3, "Sat", 12],
    ],
  );
  // Across a month end.
  assert.deepEqual(
    dayTiles("2026-12-30T10:00:00+02:00").map((t) => t.date),
    [30, 31, 1, 2],
  );
});

test("the saved value is ISO in Africa/Johannesburg: Wednesday at 14:00 is 2026-12-09T14:00:00+02:00", async () => {
  const saved: CallBackPayload[] = [];
  const { body, fireEvent } = await draw(blank, {
    onSave: (p) => saved.push(p),
  });
  fireEvent.click(day(body, /^Wed/));
  fireEvent.click(hourPill(body, "14:00"));
  fireEvent.click(save(body));
  assert.deepEqual(saved, [
    { result: "call_back", callBackAt: "2026-12-09T14:00:00+02:00" },
  ]);
});

test("Save: two taps in the same batch post only once", async () => {
  const saved: CallBackPayload[] = [];
  const { body, fireEvent, act } = await draw(board, {
    onSave: (p) => saved.push(p),
  });
  const button = save(body);
  await act(async () => {
    fireEvent.click(button);
    fireEvent.click(button);
  });
  assert.deepEqual(saved, [
    {
      result: "call_back",
      callBackAt: "2026-12-08T14:00:00+02:00",
      note: "He was with a customer. Asked for after lunch.",
    },
  ]);
});

test("the note goes with the time, trimmed, and is left out when empty", async () => {
  const saved: CallBackPayload[] = [];
  const { body, fireEvent } = await draw(board, {
    onSave: (p) => saved.push(p),
  });
  fireEvent.change(body.getByLabelText("Note for yourself"), {
    target: { value: "  After lunch  " },
  });
  fireEvent.click(save(body));
  fireEvent.change(body.getByLabelText("Note for yourself"), {
    target: { value: "   " },
  });
  fireEvent.click(save(body));
  assert.deepEqual(saved, [
    {
      result: "call_back",
      callBackAt: "2026-12-08T14:00:00+02:00",
      note: "After lunch",
    },
    { result: "call_back", callBackAt: "2026-12-08T14:00:00+02:00" },
  ]);
});

test("Save waits for a day and an hour", async () => {
  const saved: CallBackPayload[] = [];
  const { body, fireEvent } = await draw(blank, {
    onSave: (p) => saved.push(p),
  });
  assert.equal(disabled(body), true);
  fireEvent.click(day(body, /^Thu/));
  assert.equal(disabled(body), true, "a day alone is not enough");
  fireEvent.click(save(body));
  assert.equal(saved.length, 0);
  fireEvent.click(hourPill(body, "09:00"));
  assert.equal(disabled(body), false);
});

test("an hour that has gone today cannot be picked, but is fine on another day", async () => {
  const late = vmWith({ now: "2026-12-08T10:30:00+02:00", day: 0, hour: null });
  const { body, fireEvent } = await draw(late);
  assert.equal(hourPill(body, "09:00").getAttribute("aria-disabled"), "true");
  assert.equal(hourPill(body, "10:00").getAttribute("aria-disabled"), "true");
  assert.equal(hourPill(body, "11:00").getAttribute("aria-disabled"), null);
  fireEvent.click(day(body, /^Wed/));
  assert.equal(hourPill(body, "09:00").getAttribute("aria-disabled"), null);
  assert.equal(hourGone(late.now, 0, 10), true);
  assert.equal(hourGone(late.now, 1, 9), false);
});

test("Other asks for a day: a real day is saved as written, a wrong one says so and Save waits", async () => {
  const saved: CallBackPayload[] = [];
  const { body, fireEvent } = await draw(blank, {
    onSave: (p) => saved.push(p),
  });
  assert.equal(body.queryByLabelText("Which day?"), null);
  fireEvent.click(day(body, /^Other/));
  fireEvent.click(hourPill(body, "10:00"));
  assert.equal(disabled(body), true, "no day typed yet");
  fireEvent.change(body.getByLabelText("Which day?"), {
    target: { value: "14 Dec" },
  });
  assert.ok(body.getByText("Write the day like 2026-12-14."));
  assert.equal(disabled(body), true);
  fireEvent.change(body.getByLabelText("Which day?"), {
    target: { value: "2026-12-14" },
  });
  assert.equal(body.queryByText("Write the day like 2026-12-14."), null);
  fireEvent.click(save(body));
  assert.deepEqual(saved, [
    { result: "call_back", callBackAt: "2026-12-14T10:00:00+02:00" },
  ]);
});

test("callBackAt: a time in the past, a day that does not exist and one too far ahead are refused", () => {
  const now = "2026-12-08T08:30:00+02:00";
  assert.equal(callBackAt(now, 1, "", 14), "2026-12-09T14:00:00+02:00");
  assert.equal(callBackAt(now, 0, "", 8), null, "08:00 is before 08:30");
  assert.equal(callBackAt(now, "other", "2026-02-30", 10), null, "30 February");
  assert.equal(callBackAt(now, "other", "2026-12-07", 10), null, "yesterday");
  assert.equal(
    callBackAt(now, "other", "2026-12-14", 10),
    "2026-12-14T10:00:00+02:00",
  );
  assert.equal(
    callBackAt(now, "other", "2027-06-01", 10),
    null,
    "more than 90 days ahead",
  );
  assert.equal(callBackAt(now, null, "", 10), null);
  assert.equal(callBackAt(now, 1, "", null), null);
  assert.deepEqual(parseOtherDay("2026-12-14"), {
    year: 2026,
    month: 12,
    day: 14,
  });
  assert.equal(parseOtherDay("2026-13-01"), null);
  assert.equal(
    callBackPayload(now, 1, "", 9, "")?.callBackAt,
    "2026-12-09T09:00:00+02:00",
  );
});

test("a different call starts the form over; the same call keeps what was picked", async () => {
  const { body, show, fireEvent } = await draw(blank);
  fireEvent.click(day(body, /^Fri/));
  show(blank);
  assert.equal(day(body, /^Fri/).getAttribute("aria-pressed"), "true");
  show(
    vmWith({
      callId: "c-99",
      business: "Kasi Coals",
      day: null,
      hour: null,
      note: "",
    }),
  );
  assert.equal(day(body, /^Fri/).getAttribute("aria-pressed"), "false");
  assert.ok(body.getByText("Kasi Coals"));
});

test("while saving the button ignores taps; a failed save says so", async () => {
  const saved: CallBackPayload[] = [];
  const { body, show, fireEvent } = await draw(board, {
    onSave: (p) => saved.push(p),
    saving: true,
  });
  fireEvent.click(save(body));
  assert.equal(saved.length, 0);
  show(board, { onSave: (p) => saved.push(p), failed: true });
  assert.ok(body.getByText(/could not save that/));
});
