// client/Approve behaviour: the rows and their answers, Looks good reports the post, Fix this opens the Change screen
// with that post attached, an answered row has no buttons. The pixels and the exact copy are checked by
// `pnpm -C portals/client test:screens` (visual entry client/Approve).
import assert from "node:assert/strict";
import { test } from "node:test";
import { fixtureOf, setupDom } from "../../tests/unit/dom-p4.ts";
import { type ApproveVm, fixHref } from "./Approve.vm.ts";

setupDom();
const fixture = fixtureOf<ApproveVm>("Approve");

type Calls = { ok: string[]; fix: string[] };

async function draw(vm: ApproveVm, calls?: Calls) {
  const { createElement } = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const { ApproveScreen } = await import("./Approve.tsx");
  const props = (next: ApproveVm) => ({
    vm: next,
    onOk: (id: string) => calls?.ok.push(id),
    onFix: (id: string, event: { preventDefault(): void }) => {
      calls?.fix.push(id);
      event.preventDefault();
    },
  });
  const view = render(createElement(ApproveScreen, props(vm)));
  const show = (next: ApproveVm) =>
    view.rerender(createElement(ApproveScreen, props(next)));
  return { ...view, show, fireEvent, body: within(document.body) };
}

const rowOf = (container: HTMLElement, text: string) =>
  Array.from(container.querySelectorAll("main li")).find((li) =>
    li.textContent?.includes(text),
  ) as HTMLElement;

test("approve_rows: title, sub, row 1 answered with no buttons, rows 2 and 3 with Looks good and Fix this, the footer link", async () => {
  const { body, container } = await draw(fixture);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Check your posts",
  );
  assert.ok(
    body.getByText(
      "We post these for you this week. Say nothing and they go out on the day.",
    ),
  );
  assert.ok(body.getByText("December, week 2"));

  const first = rowOf(container, "Goes out Monday, 10:00");
  assert.ok(first.textContent?.includes("You said it looks good"));
  assert.equal(
    first.querySelectorAll("button, a").length,
    0,
    "an answered post has no buttons",
  );

  for (const when of ["Goes out Wednesday, 12:00", "Goes out Friday, 10:00"]) {
    const row = rowOf(container, when);
    assert.ok(row, when);
    assert.deepEqual(
      Array.from(row.querySelectorAll("button, a")).map((el) => el.textContent),
      ["Looks good", "Fix this"],
      when,
    );
  }
  assert.equal(body.getAllByRole("button", { name: "Looks good" }).length, 2);

  const footer = body.getByRole("link", { name: /Change this/ });
  assert.equal(footer.textContent, "Want to OK every post first? Change this");
  assert.equal(footer.getAttribute("href"), "/posts/settings");
});

test("fix_this_opens_Change_with_the_post_attached: /change?post=p2 and the callback gets p2", async () => {
  const calls: Calls = { ok: [], fix: [] };
  const { body, fireEvent } = await draw(fixture, calls);
  const fixes = body.getAllByRole("link", { name: "Fix this" });
  assert.deepEqual(
    fixes.map((a) => a.getAttribute("href")),
    ["/change?post=p2", "/change?post=p3"],
  );
  fireEvent.click(fixes[0] as HTMLElement);
  assert.deepEqual(calls.fix, ["p2"]);
  assert.deepEqual(calls.ok, [], "Fix this does not answer Looks good");
  fireEvent.click(fixes[1] as HTMLElement);
  assert.deepEqual(calls.fix, ["p2", "p3"]);
});

test("Looks good reports the post it is on and nothing else", async () => {
  const calls: Calls = { ok: [], fix: [] };
  const { body, fireEvent } = await draw(fixture, calls);
  const buttons = body.getAllByRole("button", { name: "Looks good" });
  fireEvent.click(buttons[1] as HTMLElement);
  assert.deepEqual(calls.ok, ["p3"]);
  fireEvent.click(buttons[0] as HTMLElement);
  assert.deepEqual(calls.ok, ["p3", "p2"]);
  assert.deepEqual(calls.fix, []);
});

test("a new view model changes the rows: once p2 is answered its buttons go (nothing is seeded once)", async () => {
  const { body, container, show } = await draw(fixture);
  assert.equal(body.getAllByRole("button", { name: "Looks good" }).length, 2);
  show({
    ...fixture,
    posts: fixture.posts.map((post) =>
      post.id === "p2" ? { ...post, answer: "ok" as const } : post,
    ),
  });
  assert.equal(body.getAllByRole("button", { name: "Looks good" }).length, 1);
  assert.ok(
    rowOf(container, "Goes out Wednesday, 12:00").textContent?.includes(
      "You said it looks good",
    ),
  );
  assert.equal(body.getAllByRole("link", { name: "Fix this" }).length, 1);
});

test("the Fix this address names the post and escapes it", () => {
  assert.equal(fixHref("p2"), "/change?post=p2");
  assert.equal(fixHref("a&b=c"), "/change?post=a%26b%3Dc");
});

test("a day this build does not know is refused, never drawn", async () => {
  const bad = {
    ...fixture,
    posts: [{ ...fixture.posts[0], day: "someday" }],
  } as unknown as ApproveVm;
  const { createElement } = await import("react");
  const { render } = await import("@testing-library/react");
  const { ApproveScreen } = await import("./Approve.tsx");
  const quiet = console.error;
  console.error = () => {};
  try {
    assert.throws(
      () => render(createElement(ApproveScreen, { vm: bad })),
      /unknown day: someday/,
    );
  } finally {
    console.error = quiet;
  }
});

test("the footer link to the posting setting comes from the view model", async () => {
  const { body, show } = await draw(fixture);
  assert.equal(
    body.getByRole("link", { name: /Change this/ }).getAttribute("href"),
    "/posts/settings",
  );
  show({ ...fixture, settingsHref: "/posting" });
  assert.equal(
    body.getByRole("link", { name: /Change this/ }).getAttribute("href"),
    "/posting",
  );
});

test("the week and its arrows come from the view model", async () => {
  const { body, show } = await draw(fixture);
  assert.equal(
    body.getByRole("link", { name: "Older week" }).getAttribute("href"),
    "/posts/week/2026-12-01",
  );
  assert.ok(body.queryByRole("link", { name: "Newer week" }) === null);
  show({
    ...fixture,
    label: "December, week 3",
    olderHref: null,
    newerHref: "/posts/week/2026-12-22",
  });
  assert.ok(body.getByText("December, week 3"));
  assert.ok(body.queryByRole("link", { name: "Older week" }) === null);
  assert.equal(
    body.getByRole("link", { name: "Newer week" }).getAttribute("href"),
    "/posts/week/2026-12-22",
  );
});
