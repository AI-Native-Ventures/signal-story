// entrepreneur/Alerts behaviour: rows newest first with their ages, the unread dots, and the WhatsApp switch that goes back when the
// PATCH fails. The pixels and the exact copy are checked by `pnpm -C portals/entrepreneur test:screens` (entrepreneur/Alerts).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { useState } from "react";
import { testing, installDom } from "../../tests/unit/entry/dom-kit.ts";
import {
  type AlertsVm,
  ageOf,
  newestFirst,
  notifyBody,
  notifyFailed,
  notifySaved,
  notifyToggled,
  unreadCount,
} from "./Alerts.vm.ts";

const fixture: AlertsVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/entrepreneur/Alerts.json",
    ),
    "utf8",
  ),
);

installDom();

/** The page as the route holds it, with a fake PATCH /api/ss/team/me that answers when the test says so. */
async function draw(start: AlertsVm) {
  const { render, within, fireEvent, act } = await testing();
  const { AlertsScreen } = await import("./Alerts.tsx");
  const patches: Array<{ notifyWhatsapp: boolean }> = [];
  const pending: Array<(ok: boolean) => void> = [];
  const opened: string[] = [];
  const seen = { vm: start };
  function Host() {
    const [vm, setVm] = useState(start);
    seen.vm = vm;
    return (
      <AlertsScreen
        vm={vm}
        onNotify={() => {
          if (vm.saving) return;
          const next = notifyToggled(vm);
          setVm(next);
          patches.push(notifyBody(next));
          pending.push((ok) =>
            setVm((now) => (ok ? notifySaved(now) : notifyFailed(now))),
          );
        }}
        onOpen={(row, event) => {
          event.preventDefault();
          opened.push(row.id);
        }}
      />
    );
  }
  const view = render(<Host />);
  const body = within(document.body);
  const answer = (ok: boolean) => act(async () => pending.shift()?.(ok));
  const toggle = () =>
    body.getByRole("button", { name: /^Also send these on WhatsApp/ });
  return {
    ...view,
    fireEvent,
    act,
    body,
    patches,
    answer,
    toggle,
    opened,
    seen,
  };
}

test("the board: rows newest first, with 10 min, 3 hours, Today, Today and 30 Nov", async () => {
  const { body, container } = await draw(fixture);
  assert.equal(body.getByRole("heading", { level: 1 }).textContent, "Alerts");
  const rows = [...container.querySelectorAll("li")].map(
    (li) => li.textContent ?? "",
  );
  assert.equal(rows.length, 5);
  const expected: Array<[string, string, string]> = [
    ["Corner Bakery paid", "You now earn R50 a month", "10 min"],
    [
      "Nomsa Beauty asked a question",
      "A page for her second branch",
      "3 hours",
    ],
    ["Call back due at 14:00", "Bheki Auto Electric", "Today"],
    ["2 new calls on your list", "Jozi Tiles, Zama Hair Studio", "Today"],
    ["November paid: R800", "To Capitec, ending 4410", "30 Nov"],
  ];
  expected.forEach(([title, detail, age], i) => {
    for (const part of [title, detail, age])
      assert.ok(
        rows[i]?.includes(part),
        `row ${i + 1} has "${part}": ${rows[i]}`,
      );
  });
});

test("rows given out of order are shown newest first", async () => {
  const shuffled = { ...fixture, rows: [...fixture.rows].reverse() };
  assert.deepEqual(
    newestFirst(shuffled.rows).map((r) => r.id),
    ["a5", "a4", "a3", "a2", "a1"],
  );
  const { container } = await draw(shuffled);
  const first = container.querySelector("li")?.textContent ?? "";
  assert.ok(first.includes("Corner Bakery paid"));
});

test("ages: now, minutes, hours, today, and a date after midnight in South Africa", () => {
  const now = "2026-12-01T15:00:00.000Z";
  const at = (iso: string) => ageOf(iso, now);
  assert.deepEqual(at("2026-12-01T14:59:40.000Z"), { kind: "now" });
  assert.deepEqual(
    at("2026-12-01T15:30:00.000Z"),
    { kind: "now" },
    "a clock a little ahead is now",
  );
  assert.deepEqual(at("2026-12-01T14:50:00.000Z"), { kind: "minutes", n: 10 });
  assert.deepEqual(at("2026-12-01T14:00:01.000Z"), { kind: "minutes", n: 59 });
  assert.deepEqual(at("2026-12-01T14:00:00.000Z"), { kind: "hours", n: 1 });
  assert.deepEqual(at("2026-12-01T12:00:00.000Z"), { kind: "hours", n: 3 });
  assert.deepEqual(at("2026-12-01T09:00:00.000Z"), { kind: "today" });
});

test("ages: a time before midnight SAST is yesterday's date", () => {
  const now = "2026-12-01T15:00:00.000Z";
  assert.deepEqual(ageOf("2026-11-30T21:59:00.000Z", now), {
    kind: "date",
    day: 30,
    month: 11,
  });
  assert.deepEqual(
    ageOf("2026-11-30T22:00:00.000Z", now),
    { kind: "today" },
    "midnight SAST starts 1 Dec",
  );
  assert.deepEqual(ageOf("2026-11-30T17:00:00.000Z", now), {
    kind: "date",
    day: 30,
    month: 11,
  });
  assert.deepEqual(ageOf("not a time", now), { kind: "today" });
});

test("the unread dots and the bell count follow the rows", async () => {
  assert.equal(unreadCount(fixture.rows), 2);
  const { body, container } = await draw(fixture);
  assert.equal(body.getAllByRole("img", { name: "New" }).length, 2);
  assert.ok(body.getByRole("link", { name: "Alerts, 2 new" }));
  const firstRow = container.querySelectorAll("li")[0];
  const thirdRow = container.querySelectorAll("li")[2];
  assert.ok(firstRow?.querySelector('[role="img"]'));
  assert.equal(thirdRow?.querySelector('[role="img"]'), null);
});

test("a row is a link, and a click on it is handed to the owner", async () => {
  const { body, fireEvent, opened } = await draw(fixture);
  const link = body.getByText("Corner Bakery paid").closest("a");
  assert.equal(link?.getAttribute("href"), "/clients/corner-bakery");
  fireEvent.click(link as HTMLElement);
  assert.deepEqual(opened, ["a5"]);
});

test("a tap on the WhatsApp switch turns it at once, sends PATCH { notifyWhatsapp }, and keeps it when the server says yes", async () => {
  const { toggle, patches, answer } = await draw(fixture);
  assert.equal(toggle().textContent, "Also send these on WhatsApp: on");
  const { fireEvent } = await testing();
  fireEvent.click(toggle());
  assert.deepEqual(patches, [{ notifyWhatsapp: false }]);
  assert.equal(toggle().textContent, "Also send these on WhatsApp: off");
  assert.equal(
    toggle().getAttribute("aria-busy"),
    "true",
    "the loading look while it saves",
  );
  await answer(true);
  assert.equal(toggle().textContent, "Also send these on WhatsApp: off");
  assert.equal(toggle().getAttribute("aria-busy"), null);
  fireEvent.click(toggle());
  assert.deepEqual(patches, [
    { notifyWhatsapp: false },
    { notifyWhatsapp: true },
  ]);
});

test("a failed PATCH puts the switch back and shows the error state", async () => {
  const { toggle, patches, answer, body, container } = await draw(fixture);
  const { fireEvent } = await testing();
  fireEvent.click(toggle());
  assert.equal(toggle().textContent, "Also send these on WhatsApp: off");
  await answer(false);
  assert.equal(
    toggle().textContent,
    "Also send these on WhatsApp: on",
    "back where it was",
  );
  assert.ok(body.getByText("That did not save. Try again."));
  assert.equal(toggle().getAttribute("aria-busy"), null);
  assert.equal(
    container.querySelectorAll("li").length,
    5,
    "the rows are untouched",
  );
  fireEvent.click(toggle());
  assert.equal(
    body.queryByText("That did not save. Try again."),
    null,
    "a new try clears the sentence",
  );
  assert.equal(patches.length, 2);
});

test("a second tap while the change is on its way sends nothing more", async () => {
  const { toggle, patches, answer } = await draw(fixture);
  const { fireEvent } = await testing();
  fireEvent.click(toggle());
  fireEvent.click(toggle());
  fireEvent.click(toggle());
  assert.equal(patches.length, 1);
  await answer(true);
  assert.equal(
    notifyToggled({ ...fixture, saving: true }).notifyWhatsapp,
    true,
    "a toggle while saving changes nothing",
  );
});

test("notifyFailed does nothing when no change was on its way", () => {
  assert.equal(notifyFailed(fixture), fixture);
});

test("no alerts: the page says so and the switch is still there", async () => {
  const { body, container } = await draw({ ...fixture, rows: [] });
  assert.equal(container.querySelectorAll("li").length, 0);
  assert.ok(body.getByText("Nothing yet. New alerts show up here."));
  assert.ok(body.getByRole("button", { name: /^Also send these on WhatsApp/ }));
});
