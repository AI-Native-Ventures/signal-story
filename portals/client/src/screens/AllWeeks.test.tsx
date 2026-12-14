// client/AllWeeks behaviour: the four rows of one month (this week, an older week, two weeks not made yet), the singular
// copy, and that a week not made yet shows only when it is ready, never a link or a picture.
import assert from "node:assert/strict";
import { test } from "node:test";
import { fixtureOf, setupDom } from "../../tests/unit/dom-p4.ts";
import type { AllWeeksVm } from "./AllWeeks.vm.ts";

setupDom();
const december = fixtureOf<AllWeeksVm>("AllWeeks");

async function draw(vm: AllWeeksVm) {
  const { createElement } = await import("react");
  const { render, within } = await import("@testing-library/react");
  const { AllWeeksScreen } = await import("./AllWeeks.tsx");
  const view = render(createElement(AllWeeksScreen, { vm }));
  const show = (next: AllWeeksVm) =>
    view.rerender(createElement(AllWeeksScreen, { vm: next }));
  return { ...view, show, body: within(document.body) };
}

const rows = (root: HTMLElement) =>
  Array.from(root.querySelectorAll("main ul > li")).map((li) => li.textContent);

test("one_month: Week 2 This week. 3 posts, Week 1 3 posts, Week 3 Ready on Monday, Week 4 Ready the Monday after", async () => {
  const { container } = await draw(december);
  assert.deepEqual(rows(container), [
    "Week 2This week. 3 posts",
    "Week 13 posts",
    "Week 3Ready on Monday",
    "Week 4Ready the Monday after",
  ]);
});

test("the made weeks are links to their week with three small pictures, the others are not links and have no picture", async () => {
  const { container, body } = await draw(december);
  const links = Array.from(container.querySelectorAll("main ul a")).map((a) =>
    a.getAttribute("href"),
  );
  assert.deepEqual(links, ["/posts/week/2026-12-08", "/posts/week/2026-12-01"]);
  const items = Array.from(container.querySelectorAll("main ul > li"));
  assert.deepEqual(
    items.map((li) => li.querySelectorAll("img").length),
    [3, 3, 0, 0],
  );
  assert.equal(
    body.queryAllByRole("link", { name: /Week 3|Week 4/ }).length,
    0,
  );
  assert.equal(
    container.querySelectorAll("img[alt='']").length,
    6,
    "the small pictures are decoration: the row's text names the week",
  );
});

test("future weeks show no text of their own: nothing but the week and when it is ready", async () => {
  const { container } = await draw({
    ...december,
    weeks: december.weeks.map((week) =>
      week.kind === "next" || week.kind === "later"
        ? {
            ...week,
            postCount: 3,
            href: `/posts/week/${week.id}`,
            thumbs: ["/ui-refs/fixtures/images/sample-post-1.webp"],
          }
        : week,
    ),
  });
  const future = Array.from(container.querySelectorAll("main ul > li")).slice(
    2,
  );
  for (const li of future) {
    assert.equal(li.querySelectorAll("img").length, 0);
    assert.equal(
      li.querySelectorAll("a").length,
      0,
      "a week not made yet is never a link, even if the server sent an address",
    );
  }
  assert.deepEqual(rows(container).slice(2), [
    "Week 3Ready on Monday",
    "Week 4Ready the Monday after",
  ]);
});

test("singular_copy: 1 post, and This week. 1 post", async () => {
  const { body } = await draw({
    ...december,
    weeks: december.weeks.map((week) =>
      week.kind === "this" || week.kind === "past"
        ? { ...week, postCount: 1 }
        : week,
    ),
  });
  assert.ok(body.getByText("This week. 1 post"));
  assert.ok(body.getByText("1 post"));
});

test("a week kind this build does not know is refused, never drawn", async () => {
  const bad = {
    ...december,
    weeks: [{ ...december.weeks[0], kind: "someday" }],
  } as unknown as AllWeeksVm;
  const { createElement } = await import("react");
  const { render } = await import("@testing-library/react");
  const { AllWeeksScreen } = await import("./AllWeeks.tsx");
  const quiet = console.error;
  console.error = () => {};
  try {
    assert.throws(
      () => render(createElement(AllWeeksScreen, { vm: bad })),
      /unknown week kind: someday/,
    );
  } finally {
    console.error = quiet;
  }
});

test("the month, its arrows and the way to the month picker come from the view model", async () => {
  const { body, show } = await draw(december);
  assert.ok(body.getByText("December 2026"));
  assert.equal(
    body.getByRole("link", { name: "Older month" }).getAttribute("href"),
    "/posts/weeks/2026-11",
  );
  assert.ok(body.queryByRole("link", { name: "Newer month" }) === null);
  assert.equal(
    body.getByRole("link", { name: /Pick a month/ }).getAttribute("href"),
    "/posts/months",
  );
  assert.equal(
    body.getByRole("link", { name: "Back" }).getAttribute("href"),
    "/posts",
  );
  show({
    ...december,
    monthLabel: "November 2026",
    olderHref: null,
    newerHref: "/posts/weeks/2026-12",
  });
  assert.ok(body.getByText("November 2026"));
  assert.ok(body.queryByRole("link", { name: "Older month" }) === null);
  assert.equal(
    body.getByRole("link", { name: "Newer month" }).getAttribute("href"),
    "/posts/weeks/2026-12",
  );
});
