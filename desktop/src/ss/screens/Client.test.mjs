// P4-T11: one client. The header, the four figures, the website, contact and plan facts, the history, money left empty for an
// admin who may not see it, cards that are not drawn when there is nothing to show, and the four buttons.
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
const fixture = () =>
  JSON.parse(readFileSync(path.join(fixtures, "Client.json"), "utf8"));

async function show(props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { ClientScreen } = await import("./Client.tsx");
  const make = (p) =>
    createElement(ClientScreen, { vm: fixture(), ...props, ...p });
  const view = rtl.render(make({}));
  return { ...rtl, rerender: (p) => view.rerender(make(p)) };
}

/** The label and value pairs of the card with this heading. */
function facts(t, title) {
  const card = t.screen.getByRole("region", { name: title });
  const list = card.querySelector("dl");
  const out = [];
  for (const term of list.querySelectorAll("dt")) {
    out.push([term.textContent, term.nextElementSibling.textContent]);
  }
  return out;
}

test("one_client: the title, badge, summary and the four figures", async () => {
  const t = await show();
  assert.equal(
    t.screen.getByRole("heading", { level: 1 }).textContent,
    "Sbu's Car Wash",
  );
  const badge = t.screen.getAllByText("Paid")[0];
  assert.equal(badge.getAttribute("data-tone"), "success");
  assert.ok(
    document.body.textContent.includes(
      "Car wash, Katlehong. Client since November.",
    ),
  );
  const figures = [...document.querySelectorAll("dl.ss-stat-tile")].map((dl) =>
    [...dl.children].map((c) => c.textContent),
  );
  assert.deepEqual(figures, [
    ["Pays a month", "R1,000"],
    ["Paid so far", "R2,000"],
    ["Posts made", "21"],
    ["Open requests", "1"],
  ]);
});

test("the website, contact and plan cards say what the board says", async () => {
  const t = await show();
  assert.deepEqual(facts(t, "Website"), [
    ["Live at", "sbu.signalstory.co.za"],
    ["Own address", "sbuscarwash.co.za"],
    ["Last change", "3 December, new prices"],
  ]);
  assert.deepEqual(facts(t, "Contact"), [
    ["Owner", "Sbu Mokoena"],
    ["WhatsApp", "083 555 0178"],
    ["Brought in by", "Lerato K."],
    ["Joined on", "R1,000 a month"],
    ["She earns", "R300 a month, 30%"],
    ["Looked after by", "Success"],
  ]);
  assert.deepEqual(facts(t, "Plan"), [
    ["Website and 3 posts a week", "R500"],
    ["We post for you", "R500"],
    ["Next payment", "25 December"],
    ["Paying with", "Debit order"],
  ]);
});

test("posts and requests tables, with the board's badge colours", async () => {
  const t = await show();
  const posts = t.screen.getByRole("table", { name: "Posts this week" });
  const postRows = [...posts.querySelectorAll("tbody tr")].map((row) =>
    [...row.children].map((c) => c.textContent),
  );
  assert.deepEqual(postRows, [
    ["Full valet specialR180 this week only", "Monday 10:00", "Posted"],
    [
      "Before and afterA bakkie we did on Saturday",
      "Wednesday 12:00",
      "Client said OK",
    ],
    ["Open on SundaysFrom 08:00 to 14:00", "Friday 10:00", "Waiting for OK"],
  ]);
  assert.equal(
    t.within(posts).getByText("Waiting for OK").getAttribute("data-tone"),
    "neutral",
  );
  assert.equal(
    t.within(posts).getByText("Posted").getAttribute("data-tone"),
    "success",
  );
  assert.ok(t.screen.getByText("We post for them"));
  const requests = t.screen.getByRole("table", { name: "Requests" });
  assert.deepEqual(
    [...requests.querySelectorAll("tbody tr")].map((row) =>
      [...row.children].map((c) => c.textContent),
    ),
    [
      ["3 Dec", "Change the prices on the wash menu", "Done"],
      ["1 Dec", "Sent 4 new photos", "Used in posts"],
      ["Today", "Asks about adding Google care", "Success answered"],
    ],
  );
});

test("history is drawn in the order given, the first line Today and Asked about Google care", async () => {
  const t = await show();
  const history = t.screen.getByRole("region", { name: "History" });
  const lines = [...history.querySelectorAll("li")].map((li) =>
    [...li.children].map((c) => c.textContent),
  );
  assert.deepEqual(lines[0], [
    "Today",
    "Asked about Google care. Success answered.",
  ]);
  assert.deepEqual(
    lines.map((l) => l[0]),
    ["Today", "25 Nov", "3 Dec", "14 Nov", "7 Nov"],
  );
});

test("an admin who may not see money gets empty money figures and no amount in the cards", async () => {
  const vm = fixture();
  vm.tiles.paysCents = null;
  vm.tiles.paidSoFarCents = null;
  vm.contact.joinedCents = null;
  vm.contact.earns = { cents: null, percent: 30 };
  for (const line of vm.plan.lines) line.cents = null;
  vm.history = vm.history.filter((h) => !h.text.startsWith("Paid"));
  const t = await show({ vm });
  const figures = [...document.querySelectorAll("dl.ss-stat-tile")].map(
    (dl) => dl.lastElementChild.textContent,
  );
  assert.deepEqual(figures, ["", "", "21", "1"]);
  assert.deepEqual(
    facts(t, "Contact").filter(([label]) =>
      ["Joined on", "She earns"].includes(label),
    ),
    [
      ["Joined on", ""],
      ["She earns", ""],
    ],
  );
  assert.deepEqual(facts(t, "Plan").slice(0, 2), [
    ["Website and 3 posts a week", ""],
    ["We post for you", ""],
  ]);
  // No rand amount in the figures, the contact card or the plan card (post and history text is the server's own words).
  for (const name of ["Contact", "Plan"]) {
    assert.doesNotMatch(
      t.screen.getByRole("region", { name }).textContent,
      /R\d/,
    );
  }
  for (const dl of document.querySelectorAll("dl.ss-stat-tile")) {
    assert.doesNotMatch(dl.textContent, /R\d/);
  }
});

test("nothing to show means no card: no own address, no last change, no posts, nobody earning", async () => {
  const vm = fixture();
  vm.website.ownAddress = null;
  vm.website.lastChange = null;
  vm.posts = null;
  vm.contact.earns = null;
  const t = await show({ vm });
  assert.deepEqual(facts(t, "Website"), [["Live at", "sbu.signalstory.co.za"]]);
  assert.equal(
    t.screen.queryByRole("table", { name: "Posts this week" }),
    null,
  );
  assert.equal(t.screen.queryByText("We post for them"), null);
  assert.ok(!facts(t, "Contact").some(([label]) => label === "She earns"));
});

test("the payment badge follows the payment state", async () => {
  const vm = fixture();
  vm.payment = { state: "failed", failures: 2 };
  await show({ vm });
  const badge = document.querySelector("h1").nextElementSibling;
  assert.equal(badge.textContent, "Failed twice");
  assert.equal(badge.getAttribute("data-tone"), "danger");
});

test("Message, Open their portal, Open website and the Clients link each report", async () => {
  const log = [];
  const t = await show({
    onMessage: () => log.push("message"),
    onOpenPortal: () => log.push("portal"),
    onOpenWebsite: () => log.push("website"),
    onBack: () => log.push("back"),
  });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Message" }));
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Open their portal" }),
  );
  t.fireEvent.click(t.screen.getByRole("button", { name: "Open website" }));
  // The nav has a Clients link too: the back link is the one in the page.
  const back = t
    .within(document.querySelector("main"))
    .getByRole("link", { name: "Clients" });
  t.fireEvent.click(back, { ctrlKey: true });
  assert.deepEqual(log, ["message", "portal", "website"]);
  t.fireEvent.click(back);
  assert.deepEqual(log, ["message", "portal", "website", "back"]);
});
