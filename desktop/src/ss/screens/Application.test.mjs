// P5-T17: one application. The rating and the four checks, the voice note that still plays when it is not scored, her answers,
// the steps to start, the room, and Decline, Waiting list and Approve: once at a time, Approve only with the permission, and
// the "we are full" answer.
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
  const { ApplicationScreen } = await import("./Application.tsx");
  const make = (p) =>
    createElement(ApplicationScreen, {
      vm: fromFixture("Application"),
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
const card = (t, name) => t.screen.getByRole("region", { name });

test("the header: the trail, her name, New, and the three decisions", async () => {
  const t = await show();
  assert.equal(
    t.screen.getByRole("heading", { level: 1 }).textContent,
    "NPNandi P.",
  );
  assert.ok(document.body.textContent.includes("New"));
  const trail = t.screen.getByRole("navigation", { name: "Breadcrumb" });
  assert.deepEqual(
    t
      .within(trail)
      .getAllByRole("link")
      .map((a) => a.textContent),
    ["Entrepreneurs", "Applications"],
  );
  for (const name of ["Decline", "Waiting list", "Approve"]) {
    assert.ok(t.screen.getByRole("button", { name }), name);
  }
});

test("her voice note: Strong, and the four checks: clear Yes, offer Yes, price R500 a month, next step No", async () => {
  const t = await show();
  const voice = card(t, "Her voice note");
  assert.ok(voice.textContent.includes("Strong"));
  assert.equal(
    flat(voice)
      .replace(/^Her voice note Strong/, "")
      .trim()
      .endsWith(
        "Clear and easy to follow Yes Explained the offer Yes Gave the price R500 a month Asked for a next step No",
      ),
    true,
    flat(voice),
  );
});

test("a voice note not scored yet says so, and the player still works", async () => {
  const vm = fromFixture("Application");
  vm.rating = null;
  const t = await show({ vm });
  assert.ok(card(t, "Her voice note").textContent.includes("Not scored yet"));
  assert.ok(!document.body.textContent.includes("Strong"));
  const slider = t.screen.getByRole("slider");
  t.fireEvent.keyDown(slider, { key: "ArrowRight" });
  assert.equal(slider.getAttribute("aria-valuetext"), "0:15 of 0:31");
});

test("the player: 0:31 long, 40 bars with the first 14 played, and the arrow keys scrub it", async () => {
  const t = await show();
  const voice = card(t, "Her voice note");
  assert.ok(voice.textContent.includes("0:31"));
  const slider = t.within(voice).getByRole("slider");
  assert.equal(slider.getAttribute("aria-valuetext"), "0:10 of 0:31");
  const bars = [...slider.children];
  assert.equal(bars.length, 40);
  assert.equal(
    bars.filter((b) => b.getAttribute("data-played") === "true").length,
    14,
  );
  t.fireEvent.keyDown(slider, { key: "End" });
  assert.equal(slider.getAttribute("aria-valuetext"), "0:31 of 0:31");
  assert.equal(
    [...slider.children].filter((b) => b.getAttribute("data-played") === "true")
      .length,
    40,
  );
  t.fireEvent.keyDown(slider, { key: "Home" });
  assert.equal(slider.getAttribute("aria-valuetext"), "0:00 of 0:31");
});

test("pressing the middle of the bars seeks to half way: 20 of 40 bars played", async () => {
  const t = await show();
  const slider = t.within(card(t, "Her voice note")).getByRole("slider");
  slider.setPointerCapture = () => {};
  slider.releasePointerCapture = () => {};
  [...slider.children].forEach((bar, index) => {
    bar.getBoundingClientRect = () => ({
      left: index * 6,
      right: index * 6 + 3,
      width: 3,
      top: 0,
      bottom: 0,
      height: 0,
      x: index * 6,
      y: 0,
    });
  });
  // The bars run from x 0 to x 237: half way is 118.5.
  t.fireEvent.pointerDown(slider, { clientX: 118.5, pointerId: 1 });
  assert.equal(
    [...slider.children].filter((b) => b.getAttribute("data-played") === "true")
      .length,
    20,
  );
});

test("no voice note: it says so, with no player and no checks", async () => {
  const vm = fromFixture("Application");
  vm.voice = null;
  vm.checks = null;
  vm.rating = null;
  const t = await show({ vm });
  assert.ok(document.body.textContent.includes("No voice note"));
  assert.equal(t.screen.queryByRole("slider"), null);
  assert.ok(!document.body.textContent.includes("Gave the price"));
});

test("a price not given reads No", async () => {
  const vm = fromFixture("Application");
  vm.checks.priceCents = null;
  const t = await show({ vm });
  assert.ok(flat(card(t, "Her voice note")).includes("Gave the price No"));
});

test("her answers as drawn", async () => {
  const t = await show();
  assert.equal(
    flat(card(t, "Her answers")),
    "Her answers Area Alexandra Speaks Zulu, English Hours a week 20, mostly mornings Sold by phone before Yes, 2 years in a call centre Phone Smartphone with WhatsApp WhatsApp number 073 555 0118, confirmed Came from Apply page",
  );
});

test("an invite's applicant came from Your invite; a number not confirmed says so", async () => {
  const vm = fromFixture("Application");
  vm.answers.source = { kind: "invite" };
  vm.answers.whatsapp.confirmed = false;
  vm.answers.hoursNote = undefined;
  vm.answers.soldByPhone = false;
  const t = await show({ vm });
  const text = flat(card(t, "Her answers"));
  assert.ok(text.includes("Came from Your invite"));
  assert.ok(text.includes("073 555 0118, not confirmed"));
  assert.ok(text.includes("Hours a week 20 "));
  assert.ok(text.includes("Sold by phone before No"));
});

test("the steps to start: Applied is done, Your approval is the current one, the rest are still to do", async () => {
  const t = await show();
  const steps = card(t, "Steps to start");
  const items = t.within(steps).getAllByRole("listitem");
  assert.deepEqual(
    items.map((i) => flat(i)),
    [
      "Applied Today",
      "Your approval",
      "Signs the agreement",
      "Training 5 lessons",
      "Practice call",
      "Trial calls 5 calls",
      "Payout details",
    ],
  );
  assert.equal(
    items
      .map((i) => i.querySelector("[aria-current='step']") !== null)
      .indexOf(true),
    1,
  );
});

test("the room: Active now 3 of 6, 3 calls waiting, and None in her area", async () => {
  const t = await show();
  assert.equal(
    flat(card(t, "Room")),
    "Room Active now 3 of 6 Calls waiting, not shared out 3 Others in Alexandra None",
  );
  const vm = fromFixture("Application");
  vm.room.othersInArea = 2;
  t.rerender({ vm });
  assert.ok(flat(card(t, "Room")).includes("Others in Alexandra 2"));
});

test("Approve is not drawn without ApproveEntrepreneurs; Decline and Waiting list stay", async () => {
  const vm = fromFixture("Application");
  vm.canApprove = false;
  const t = await show({ vm });
  assert.equal(t.screen.queryByRole("button", { name: "Approve" }), null);
  assert.ok(!document.body.textContent.includes("Approve"));
  assert.ok(t.screen.getByRole("button", { name: "Decline" }));
  assert.ok(t.screen.getByRole("button", { name: "Waiting list" }));
});

for (const [name, prop] of [
  ["Decline", "onDecline"],
  ["Waiting list", "onWaitingList"],
  ["Approve", "onApprove"],
]) {
  test(`${name} posts once however many times it is pressed, and the other two wait`, async () => {
    let posts = 0;
    let finish;
    const t = await show({
      [prop]: () => {
        posts += 1;
        return new Promise((resolve) => {
          finish = resolve;
        });
      },
    });
    const button = t.screen.getByRole("button", { name });
    t.fireEvent.click(button);
    t.fireEvent.click(button);
    assert.equal(posts, 1);
    assert.equal(button.getAttribute("aria-busy"), "true");
    for (const other of ["Decline", "Waiting list", "Approve"].filter(
      (n) => n !== name,
    )) {
      assert.equal(
        t.screen
          .getByRole("button", { name: other })
          .getAttribute("aria-disabled"),
        "true",
        other,
      );
    }
    await t.act(async () => {
      finish();
    });
    assert.equal(button.getAttribute("aria-busy"), null);
    assert.equal(posts, 1);
  });
}

test("Approve that comes back full says We are full, and points at the waiting list", async () => {
  const t = await show({ onApprove: async () => "full" });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Approve" }));
  await t.act(async () => {});
  assert.ok(
    document.body.textContent.includes(
      "We are full. Use the waiting list or skip it.",
    ),
  );
  // Another decision clears it.
  t.fireEvent.click(t.screen.getByRole("button", { name: "Waiting list" }));
  await t.act(async () => {});
  assert.ok(!document.body.textContent.includes("We are full"));
});

test("Approve that works says nothing is wrong", async () => {
  const t = await show({ onApprove: async () => undefined });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Approve" }));
  await t.act(async () => {});
  assert.ok(!document.body.textContent.includes("We are full"));
  assert.ok(!document.body.textContent.includes("did not go through"));
});

test("a decision that fails says so and can be tried again", async () => {
  const error = console.error;
  console.error = () => {};
  try {
    let posts = 0;
    const t = await show({
      onDecline: async () => {
        posts += 1;
        throw new Error("no");
      },
    });
    t.fireEvent.click(t.screen.getByRole("button", { name: "Decline" }));
    await t.act(async () => {});
    assert.ok(
      document.body.textContent.includes("That did not go through. Try again."),
    );
    t.fireEvent.click(t.screen.getByRole("button", { name: "Decline" }));
    assert.equal(posts, 2);
  } finally {
    console.error = error;
  }
});
