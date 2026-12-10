// P5-T17: the Applications page. The four figures, the chips that report and follow the model, the applicants with their
// rating and Open, the people who are joining with Nudge once at a time and Review calls, and copying the apply link.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});
before(() => {
  Object.assign(globalThis, {
    document: dom.window.document,
    HTMLElement: dom.window.HTMLElement,
    IS_REACT_ACT_ENVIRONMENT: true,
    window: dom.window,
  });
});
afterEach(async () => {
  const { cleanup } = await import("@testing-library/react");
  cleanup();
});
after(() => dom.window.close());

const fixtures = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../../../../ui-refs/fixtures/admin",
);
const fromFixture = (name) =>
  JSON.parse(readFileSync(path.join(fixtures, `${name}.json`), "utf8"));

async function show(props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { ApplicationsScreen } = await import("./Applications.tsx");
  const make = (p) =>
    createElement(ApplicationsScreen, {
      vm: fromFixture("Applications"),
      ...props,
      ...p,
    });
  const view = rtl.render(make({}));
  return { ...rtl, rerender: (p) => view.rerender(make(p)) };
}

/** The words under a node, each piece of text on its own with a space between, so cells do not run together. */
const flat = (node) => {
  const words = [];
  const walk = (n) => {
    if (n.nodeType === 3) {
      const text = n.textContent.replace(/\s+/g, " ").trim();
      if (text) words.push(text);
    } else {
      for (const child of n.childNodes) walk(child);
    }
  };
  walk(node);
  return words.join(" ");
};

test("the four figures as drawn", async () => {
  const t = await show();
  const text = document.body.textContent;
  for (const word of [
    "New",
    "4",
    "Oldest: 2 days",
    "Joining",
    "3",
    "1 on trial calls",
    "Active",
    "3 of 6",
    "Room for 3 more",
    "Waiting list",
  ]) {
    assert.ok(text.includes(word), word);
  }
  assert.equal(t.screen.getAllByRole("term").length, 4);
});

test("a full house says Full, and no one on trial calls draws no caption", async () => {
  const vm = fromFixture("Applications");
  vm.tiles.active = 6;
  vm.tiles.onTrialCalls = 0;
  await show({ vm });
  assert.ok(document.body.textContent.includes("6 of 6"));
  assert.ok(document.body.textContent.includes("Full"));
  assert.ok(!document.body.textContent.includes("Room for"));
  assert.ok(!document.body.textContent.includes("on trial calls"));
});

test("the header: Applications is the open tab; another tab, Invite and Copy the apply link are there", async () => {
  const tabs = [];
  const invites = [];
  const t = await show({
    onTab: (tab) => tabs.push(tab),
    onInvite: () => invites.push("invite"),
  });
  const nav = t.screen.getByRole("navigation", { name: "Entrepreneurs pages" });
  const links = t.within(nav).getAllByRole("link");
  assert.equal(links[1].getAttribute("aria-current"), "page");
  t.fireEvent.click(links[0]);
  assert.deepEqual(tabs, ["people"]);
  t.fireEvent.click(t.screen.getByRole("link", { name: "Invite" }));
  t.fireEvent.click(t.screen.getByRole("link", { name: "Invite" }), {
    ctrlKey: true,
  });
  assert.deepEqual(invites, ["invite"]);
  assert.ok(t.screen.getByRole("button", { name: "Copy the apply link" }));
});

test("the chips show the counts, the open one is pressed, another reports, the open one does not", async () => {
  const log = [];
  const t = await show({ onFilter: (f) => log.push(f) });
  const group = t.screen.getByRole("group", { name: "Show applicants" });
  const chips = t.within(group).getAllByRole("button");
  assert.deepEqual(
    chips.map((c) => c.textContent),
    ["New4", "Joining3", "Waiting list3", "Declined5"],
  );
  assert.deepEqual(
    chips.map((c) => c.getAttribute("aria-pressed")),
    ["true", "false", "false", "false"],
  );
  t.fireEvent.click(chips[0]);
  assert.deepEqual(log, []);
  t.fireEvent.click(chips[3]);
  assert.deepEqual(log, ["declined"]);
  // The chip and the rows are the model's: they move when the caller sends the next model.
  const vm = fromFixture("Applications");
  vm.filter = "declined";
  vm.applicants = [];
  t.rerender({ vm });
  assert.deepEqual(
    t
      .within(group)
      .getAllByRole("button")
      .map((c) => c.getAttribute("aria-pressed")),
    ["false", "false", "false", "true"],
  );
  assert.equal(t.screen.queryByRole("table", { name: "Applicants" }), null);
  assert.ok(document.body.textContent.includes("No one here"));
});

test("the applicants: four rows with where they came from, what they speak, the hours, the rating and when", async () => {
  const t = await show();
  const table = t.screen.getByRole("table", { name: "Applicants" });
  const rows = t.within(table).getAllByRole("row").slice(1);
  assert.deepEqual(
    rows.map((r) => flat(r).replace(/^[A-Z]{2} /, "")),
    [
      "Nandi P. Alexandra Apply page Zulu, English 20 Strong Today Open Nandi P.",
      "Kagiso R. Tembisa Thabo M. Sotho, English 30 Strong Yesterday Open Kagiso R.",
      "Bongani S. Soweto Your invite Zulu, English 10 Fair Yesterday Open Bongani S.",
      "Precious M. Daveyton Apply page Tsonga, English 15 Weak 2 days ago Open Precious M.",
    ],
  );
});

test("a voice note not scored yet says so in the table", async () => {
  const vm = fromFixture("Applications");
  vm.applicants[0].rating = null;
  const t = await show({ vm });
  const row = t.screen.getAllByText("Nandi P.")[0].closest("tr");
  assert.ok(row.textContent.includes("Not scored yet"));
});

test("Open and the name both open the application; a modified click is left to the browser", async () => {
  const log = [];
  const t = await show({ onOpenApplication: (id) => log.push(id) });
  t.fireEvent.click(t.screen.getByRole("link", { name: "Open Kagiso R." }));
  t.fireEvent.click(t.screen.getByRole("link", { name: /^Bongani S\./ }));
  t.fireEvent.click(t.screen.getByRole("link", { name: "Open Nandi P." }), {
    metaKey: true,
  });
  assert.deepEqual(log, ["app-2", "app-3"]);
  assert.equal(
    t.screen.getByRole("link", { name: "Open Nandi P." }).getAttribute("href"),
    "#entrepreneurs/applications/app-1",
  );
});

test("the people who are joining: ticks, counts, a sent agreement and Not yet, as drawn", async () => {
  const t = await show();
  const table = t.screen.getByRole("table", { name: "People who are joining" });
  const rows = t.within(table).getAllByRole("row").slice(1);
  assert.deepEqual(
    rows.map((r) => flat(r).replace(/^[A-Z]{2} /, "")),
    [
      "Ayanda K. Katlehong 3 of 5 Not yet Review calls Ayanda K.",
      "Musa T. Soweto 3 of 5 lessons Not yet Not yet Not yet Nudge Musa T.",
      "Zanele D. Katlehong Sent 5 Dec Not yet Not yet Not yet Not yet Nudge Zanele D.",
    ],
  );
  assert.equal(
    t.within(rows[0]).getAllByRole("img", { name: "Done" }).length,
    3,
  );
});

test("a joining person's name is plain text: no link that goes nowhere", async () => {
  const t = await show();
  const table = t.screen.getByRole("table", { name: "People who are joining" });
  const hrefs = t
    .within(table)
    .queryAllByRole("link")
    .map((a) => a.getAttribute("href"));
  // The only links are the Review calls button; none is "#".
  assert.deepEqual(hrefs, ["#entrepreneurs/trial"]);
});

test("Review calls goes to Ayanda's calls; Nudge is only for someone with no trial calls yet", async () => {
  const log = [];
  const t = await show({ onReviewCalls: (id) => log.push(id) });
  t.fireEvent.click(
    t.screen.getByRole("link", { name: "Review calls Ayanda K." }),
  );
  assert.deepEqual(log, ["join-1"]);
  assert.equal(t.screen.getAllByRole("button", { name: /^Nudge/ }).length, 2);
});

test("Nudge posts once with the person's id, however many times it is pressed, then can be pressed again", async () => {
  const posts = [];
  let finish;
  const t = await show({
    onNudge: (id) => {
      posts.push(id);
      return new Promise((resolve) => {
        finish = resolve;
      });
    },
  });
  const musa = t.screen.getByRole("button", { name: "Nudge Musa T." });
  const zanele = t.screen.getByRole("button", { name: "Nudge Zanele D." });
  t.fireEvent.click(musa);
  t.fireEvent.click(musa);
  t.fireEvent.click(zanele);
  assert.deepEqual(posts, ["join-2"]);
  assert.equal(musa.getAttribute("aria-busy"), "true");
  assert.equal(zanele.getAttribute("aria-busy"), null);
  await t.act(async () => {
    finish();
  });
  assert.equal(musa.getAttribute("aria-busy"), null);
  t.fireEvent.click(zanele);
  assert.deepEqual(posts, ["join-2", "join-3"]);
});

test("a Nudge that fails says so", async () => {
  const error = console.error;
  console.error = () => {};
  try {
    const t = await show({
      onNudge: async () => {
        throw new Error("no");
      },
    });
    t.fireEvent.click(t.screen.getByRole("button", { name: "Nudge Musa T." }));
    await t.act(async () => {});
    assert.ok(
      document.body.textContent.includes(
        "The reminder was not sent. Try again.",
      ),
    );
  } finally {
    console.error = error;
  }
});

test("Copy the apply link asks once, then says the link is copied", async () => {
  let asks = 0;
  let finish;
  const t = await show({
    onCopyApplyLink: () => {
      asks += 1;
      return new Promise((resolve) => {
        finish = resolve;
      });
    },
  });
  const button = t.screen.getByRole("button", { name: "Copy the apply link" });
  t.fireEvent.click(button);
  t.fireEvent.click(button);
  assert.equal(asks, 1);
  assert.equal(button.getAttribute("aria-busy"), "true");
  await t.act(async () => {
    finish();
  });
  assert.ok(t.screen.getByRole("button", { name: "Link copied" }));
  assert.ok(!document.body.textContent.includes("Copy the apply link"));
});

test("a copy that fails says so and keeps the button as it was", async () => {
  const error = console.error;
  console.error = () => {};
  try {
    const t = await show({
      onCopyApplyLink: async () => {
        throw new Error("no");
      },
    });
    t.fireEvent.click(
      t.screen.getByRole("button", { name: "Copy the apply link" }),
    );
    await t.act(async () => {});
    assert.ok(
      document.body.textContent.includes("The link was not copied. Try again."),
    );
    assert.ok(t.screen.getByRole("button", { name: "Copy the apply link" }));
  } finally {
    console.error = error;
  }
});

test("joiningAction and roomFor", async () => {
  const { joiningAction, roomFor } = await import("./Applications.vm.ts");
  const base = {
    id: "x",
    name: "A",
    area: "B",
    agreement: { kind: "done" },
    training: { kind: "done" },
    practiceCall: { kind: "done" },
    payoutDetails: { kind: "notYet" },
  };
  assert.equal(
    joiningAction({ ...base, trialCalls: { kind: "notYet" } }),
    "nudge",
  );
  assert.equal(
    joiningAction({
      ...base,
      trialCalls: { kind: "progress", done: 0, of: 5 },
    }),
    "nudge",
  );
  assert.equal(
    joiningAction({
      ...base,
      trialCalls: { kind: "progress", done: 1, of: 5 },
    }),
    "review",
  );
  assert.equal(
    joiningAction({ ...base, trialCalls: { kind: "done" } }),
    "review",
  );
  assert.equal(roomFor({ active: 3, maxActive: 6 }), 3);
  assert.equal(roomFor({ active: 8, maxActive: 6 }), 0);
});
