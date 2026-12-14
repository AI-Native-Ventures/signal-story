// client/Months behaviour: which months can be opened. Before the join month is dimmed, the current month is the accent
// tile, and no month after the current one is drawn.
import assert from "node:assert/strict";
import { test } from "node:test";
import { fixtureOf, setupDom } from "../../tests/unit/dom-p4.ts";
import { type MonthsVm, monthHref, parseYearMonth } from "./Months.vm.ts";

setupDom();
const fixture = fixtureOf<MonthsVm>("Months");

async function draw(vm: MonthsVm) {
  const { createElement } = await import("react");
  const { render, within } = await import("@testing-library/react");
  const { MonthsScreen } = await import("./Months.tsx");
  const view = render(createElement(MonthsScreen, { vm }));
  const show = (next: MonthsVm) =>
    view.rerender(createElement(MonthsScreen, { vm: next }));
  return { ...view, show, body: within(document.body) };
}

test("months: footer, Aug 2025 disabled, Sep 2025 enabled, Dec 2026 enabled, Jan 2027 absent", async () => {
  const { body } = await draw(fixture);
  assert.ok(body.getByText("You joined in September 2025."));
  const august = body.getByRole("link", { name: "August 2025" });
  assert.equal(august.getAttribute("aria-disabled"), "true");
  assert.equal(
    august.getAttribute("href"),
    null,
    "a month before the join month cannot be followed",
  );
  const september = body.getByRole("link", { name: "September 2025" });
  assert.equal(september.getAttribute("aria-disabled"), null);
  assert.equal(september.getAttribute("href"), "/posts/weeks/2025-09");
  const december = body.getByRole("link", { name: "December 2026" });
  assert.equal(december.getAttribute("href"), "/posts/weeks/2026-12");
  assert.equal(
    december.getAttribute("aria-current"),
    "date",
    "the current month is the accent tile",
  );
  assert.ok(body.queryByRole("link", { name: "January 2027" }) === null);
});

test("two years, newest first, twelve tiles each, and the join year's earlier months are the dimmed ones", async () => {
  const { container } = await draw(fixture);
  const grids = Array.from(container.querySelectorAll("ul[aria-labelledby]"));
  assert.equal(grids.length, 2);
  assert.deepEqual(
    grids.map(
      (g) =>
        document.getElementById(g.getAttribute("aria-labelledby") ?? "")
          ?.textContent,
    ),
    ["2026", "2025"],
  );
  assert.deepEqual(
    grids.map((g) => g.querySelectorAll("a").length),
    [12, 12],
  );
  const dimmed = Array.from(
    grids[1]?.querySelectorAll("a[aria-disabled='true']") ?? [],
  ).map((a) => a.textContent);
  assert.deepEqual(dimmed, [
    "Jan",
    "Feb",
    "Mar",
    "Apr",
    "May",
    "Jun",
    "Jul",
    "Aug",
  ]);
  assert.equal(grids[0]?.querySelectorAll("a[aria-disabled='true']").length, 0);
});

test("a month after the current one is not drawn: in March only Jan to Mar of that year, and no later year", async () => {
  const { body, container } = await draw({
    ...fixture,
    currentMonth: "2026-03",
    joinedMonth: "2026-02",
  });
  const grid = container.querySelector("ul[aria-labelledby]");
  assert.deepEqual(
    Array.from(grid?.querySelectorAll("a") ?? []).map((a) => a.textContent),
    ["Jan", "Feb", "Mar"],
  );
  assert.equal(container.querySelectorAll("ul[aria-labelledby]").length, 1);
  assert.equal(
    body
      .getByRole("link", { name: "January 2026" })
      .getAttribute("aria-disabled"),
    "true",
  );
  assert.equal(
    body
      .getByRole("link", { name: "February 2026" })
      .getAttribute("aria-disabled"),
    null,
  );
  assert.ok(body.getByText("You joined in February 2026."));
});

test("a new view model changes the grid (nothing is seeded once)", async () => {
  const { body, show } = await draw(fixture);
  show({ ...fixture, currentMonth: "2027-01", joinedMonth: "2026-11" });
  assert.equal(
    body
      .getByRole("link", { name: "January 2027" })
      .getAttribute("aria-current"),
    "date",
  );
  assert.equal(
    body
      .getByRole("link", { name: "October 2026" })
      .getAttribute("aria-disabled"),
    "true",
  );
  assert.ok(body.queryByRole("link", { name: "September 2025" }) === null);
});

test("the month link and the month parser", () => {
  assert.equal(monthHref(2026, 9), "/posts/weeks/2026-09");
  assert.deepEqual(parseYearMonth("2025-09"), { year: 2025, month: 9 });
  for (const bad of ["2025-13", "2025-9", "25-09", "", "2025-00"]) {
    assert.throws(() => parseYearMonth(bad), /not a month/, bad);
  }
});
