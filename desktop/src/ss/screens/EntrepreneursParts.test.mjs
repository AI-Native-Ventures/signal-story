// The shared Entrepreneurs frame and parts: where the six tabs go, the person cell with and without a link, the row of figures
// and the person header.
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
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

async function render(element) {
  const rtl = await import("@testing-library/react");
  return { ...rtl, ...rtl.render(element) };
}

const SIX = [
  "#entrepreneurs",
  "#entrepreneurs/applications",
  "#entrepreneurs/trial",
  "#entrepreneurs/commission",
  "#entrepreneurs/payouts",
  "#entrepreneurs/support",
];

test("the six tabs go where they should: People is the index, the other five are below it", async () => {
  const { createElement } = await import("react");
  const { EntrepreneursLayout, entrepreneursTabHref, ENTREPRENEURS_TABS } =
    await import("./EntrepreneursLayout.tsx");
  assert.deepEqual(
    ENTREPRENEURS_TABS.map((tab) => entrepreneursTabHref(tab)),
    SIX,
  );
  // The tabs on screen use the same function.
  const t = await render(
    createElement(EntrepreneursLayout, { active: "people", needsCount: 0 }),
  );
  const tabs = t.screen.getByRole("navigation", {
    name: "Entrepreneurs pages",
  });
  assert.deepEqual(
    t
      .within(tabs)
      .getAllByRole("link")
      .map((a) => a.getAttribute("href")),
    SIX,
  );
});

test("PersonCell with a link: an anchor, a plain click reports, a modified click does not", async () => {
  const { createElement } = await import("react");
  const { PersonCell } = await import("./EntrepreneursParts.tsx");
  const log = [];
  const t = await render(
    createElement(PersonCell, {
      name: "Thabo M.",
      area: "Tembisa",
      href: "#entrepreneurs/thabo",
      onOpen: () => log.push("open"),
    }),
  );
  const link = t.screen.getByRole("link");
  assert.equal(link.getAttribute("href"), "#entrepreneurs/thabo");
  assert.ok(link.textContent.includes("Tembisa"));
  t.fireEvent.click(link);
  t.fireEvent.click(link, { ctrlKey: true });
  assert.deepEqual(log, ["open"]);
});

test("PersonCell without a link target is plain text, not an anchor", async () => {
  const { createElement } = await import("react");
  const { PersonCell } = await import("./EntrepreneursParts.tsx");
  const t = await render(
    createElement(PersonCell, { name: "Thabo M.", area: "Tembisa" }),
  );
  assert.equal(t.screen.queryByRole("link"), null);
  assert.equal(document.querySelectorAll("a").length, 0);
  assert.ok(document.body.textContent.includes("Thabo M."));
  assert.ok(document.body.textContent.includes("Tembisa"));
});

test("PersonCell without an area shows the name alone", async () => {
  const { createElement } = await import("react");
  const { PersonCell } = await import("./EntrepreneursParts.tsx");
  await render(createElement(PersonCell, { name: "Nomsa Beauty" }));
  assert.equal(document.body.textContent, "NBNomsa Beauty");
});

test("PersonCell draws the picture at 36 unless a size is given", async () => {
  const { createElement } = await import("react");
  const { PersonCell } = await import("./EntrepreneursParts.tsx");
  const t = await render(createElement(PersonCell, { name: "Thabo M." }));
  assert.equal(
    t.container.querySelector(".ss-avatar").getAttribute("data-size"),
    "36",
  );
  t.unmount();
  const u = await render(
    createElement(PersonCell, { name: "Thabo M.", size: 52 }),
  );
  assert.equal(
    u.container.querySelector(".ss-avatar").getAttribute("data-size"),
    "52",
  );
});
