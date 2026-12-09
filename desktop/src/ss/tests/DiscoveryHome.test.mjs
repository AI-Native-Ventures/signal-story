// Behaviour of the Lead discovery home (admin/Leads): filter chips, the selection line, the resume strip, the links.
// The pixel and copy check against the board is `pnpm -C desktop test:screens --grep Leads`; this file covers what a
// picture cannot: counts, the disabled look at 0 selected, the filter, and the callbacks.
// The screen is a .tsx module, so Vite loads it (the same transform the harness uses) and jsdom draws it.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, before, describe, test } from "node:test";
import { fileURLToPath } from "node:url";
import react from "@vitejs/plugin-react";
import { JSDOM } from "jsdom";
import { createServer } from "vite";

const here = path.dirname(fileURLToPath(import.meta.url));
const desktopDir = path.resolve(here, "../../..");
const repoRoot = path.resolve(desktopDir, "..");
const fixture = JSON.parse(
  readFileSync(
    path.join(repoRoot, "ui-refs", "fixtures", "admin", "Leads.json"),
    "utf8",
  ),
);

const dom = new JSDOM("<!doctype html><body></body>", {
  url: "http://127.0.0.1/",
});
for (const name of [
  "window",
  "document",
  "navigator",
  "HTMLElement",
  "Node",
  "MouseEvent",
  "KeyboardEvent",
  "Event",
  "getComputedStyle",
]) {
  Object.defineProperty(globalThis, name, {
    value: dom.window[name],
    configurable: true,
    writable: true,
  });
}
globalThis.IS_REACT_ACT_ENVIRONMENT = true;

let server;
let rtl;
let React;
let DiscoveryHomeScreen;

before(async () => {
  server = await createServer({
    root: desktopDir,
    configFile: false,
    plugins: [react()],
    css: { postcss: { plugins: [] } },
    // No dependency scan: it would crawl Colony's own entry points, and the screen needs nothing pre-bundled.
    optimizeDeps: { noDiscovery: true, include: [] },
    server: { middlewareMode: true, hmr: false, watch: null },
    appType: "custom",
    logLevel: "error",
  });
  const mod = await server.ssrLoadModule("/src/ss/screens/DiscoveryHome.tsx");
  DiscoveryHomeScreen = mod.DiscoveryHomeScreen;
  rtl = await import("@testing-library/react");
  React = await import("react");
});

after(async () => {
  rtl?.cleanup();
  await server?.close();
});

const show = (vm = fixture, props = {}) =>
  rtl.render(
    React.createElement(DiscoveryHomeScreen, {
      vm: { ...fixture, ...vm },
      ...props,
    }),
  );
const words = (el) => el.textContent.replace(/\s+/g, " ").trim();
const industryCards = (container) => [
  ...container.querySelectorAll('a[href^="/discovery/industry/"]'),
];
const badgeCount = (container) =>
  industryCards(container).filter((card) =>
    [...card.querySelectorAll(".ss-badge")].some(
      (b) => words(b) === "Fits us now",
    ),
  ).length;

describe("filter_chips_count", () => {
  test("chips read All 51, Fits us now 24, Later 27 and the badge shows on exactly 24 cards", () => {
    const { container, unmount } = show();
    const chips = [
      ...container.querySelectorAll("button[aria-pressed]"),
    ].filter((b) => b.classList.contains("ss-filter-chip"));
    assert.deepEqual(
      chips.map((c) => [
        c.firstChild.textContent,
        c.querySelector(".ss-filter-chip__count").textContent,
      ]),
      [
        ["All", "51"],
        ["Fits us now", "24"],
        ["Later", "27"],
      ],
    );
    assert.equal(industryCards(container).length, 51);
    assert.equal(badgeCount(container), 24);
    unmount();
  });

  test("the chips narrow the grid: Fits us now shows 24 cards, Later 27 with no badge", () => {
    const { container, unmount } = show();
    const chip = (label) =>
      [...container.querySelectorAll(".ss-filter-chip")].find(
        (c) => c.firstChild.textContent === label,
      );
    rtl.fireEvent.click(chip("Fits us now"));
    assert.equal(industryCards(container).length, 24);
    assert.equal(badgeCount(container), 24);
    assert.equal(chip("Fits us now").getAttribute("aria-pressed"), "true");
    assert.equal(chip("All").getAttribute("aria-pressed"), "false");
    rtl.fireEvent.click(chip("Later"));
    assert.equal(industryCards(container).length, 27);
    assert.equal(badgeCount(container), 0);
    rtl.fireEvent.click(chip("All"));
    assert.equal(industryCards(container).length, 51);
    unmount();
  });

  test("the screen opens on the chip the view model names", () => {
    const { container, unmount } = show({ filter: "later" });
    assert.equal(industryCards(container).length, 27);
    unmount();
  });
});

describe("selection_line", () => {
  const bar = (container) =>
    rtl.within(container).getByRole("region", { name: "Selection" });
  const findProspects = (container) =>
    rtl.within(bar(container)).getByText("Find prospects").closest("a, button");

  test("two selected types read the count, then their names", () => {
    const { container, unmount } = show();
    assert.match(
      words(bar(container)),
      /^2 business types selected\. Furniture & Upholstery Repair Businesses, Custom furniture makers/,
    );
    assert.equal(findProspects(container).getAttribute("aria-disabled"), null);
    unmount();
  });

  test("Find prospects is disabled at 0 selected and does nothing", () => {
    const calls = [];
    const { container, unmount } = show(
      { selected: [] },
      { onFindProspects: (ids) => calls.push(ids) },
    );
    const button = findProspects(container);
    assert.equal(button.getAttribute("aria-disabled"), "true");
    assert.equal(button.getAttribute("href"), null);
    rtl.fireEvent.click(button);
    assert.deepEqual(calls, []);
    unmount();
  });

  test("Find prospects hands over the selected ids", () => {
    const calls = [];
    const { container, unmount } = show(undefined, {
      onFindProspects: (ids) => calls.push(ids),
    });
    rtl.fireEvent.click(findProspects(container));
    assert.deepEqual(calls, [
      ["furniture-and-upholstery-repair-businesses", "custom-furniture-makers"],
    ]);
    unmount();
  });

  test("one selected type reads in the singular", () => {
    const { container, unmount } = show({
      selected: [fixture.selected[1]],
    });
    assert.match(
      words(bar(container)),
      /^1 business type selected\. Custom furniture makers/,
    );
    unmount();
  });
});

describe("resume_strip", () => {
  const cards = (container) => [
    ...container.querySelectorAll('a[href^="/discovery/campaigns/c"]'),
  ];

  test("three cards carry their progress lines, the third is paused", () => {
    const { container, unmount } = show();
    const found = cards(container);
    assert.equal(found.length, 3);
    assert.match(words(found[0]), /412 of 500 found/);
    assert.match(words(found[1]), /260 of 400 found/);
    assert.match(words(found[2]), /400 of 600 found/);
    assert.match(words(found[0]), /Finding prospects/);
    assert.match(words(found[1]), /Finding prospects/);
    assert.match(words(found[2]), /Search paused/);
    assert.doesNotMatch(words(found[0]), /Search paused/);
    unmount();
  });

  test("the bar shows found out of target", () => {
    const { container, unmount } = show();
    const bars = [...container.querySelectorAll('[role="progressbar"]')];
    assert.deepEqual(
      bars.map((b) => [
        b.getAttribute("aria-valuenow"),
        b.getAttribute("aria-valuemax"),
      ]),
      [
        ["412", "500"],
        ["260", "400"],
        ["400", "600"],
      ],
    );
    unmount();
  });
});

describe("links and callbacks", () => {
  test("tabs, header actions and cards go to their routes", () => {
    const { container, unmount } = show();
    const href = (name) =>
      rtl.within(container).getByRole("link", { name }).getAttribute("href");
    assert.equal(href("Discover"), "/discovery");
    assert.equal(href("Campaigns"), "/discovery/campaigns");
    assert.equal(href("Leads"), "/discovery/leads");
    assert.equal(href("Add lead"), "/discovery/leads/add");
    assert.equal(href("New campaign"), "/discovery/campaigns/new");
    assert.equal(href("All campaigns"), "/discovery/campaigns");
    unmount();
  });

  test("Discover is the open tab", () => {
    const { container, unmount } = show();
    const tabs = rtl.within(container).getByRole("navigation", {
      name: "Lead discovery",
    });
    const current = tabs.querySelector('[aria-current="page"]');
    assert.equal(words(current), "Discover");
    unmount();
  });

  test("a plain click on a card calls onOpenIndustry or onOpenCampaign with its id", () => {
    const industries = [];
    const campaigns = [];
    const { container, unmount } = show(undefined, {
      onOpenIndustry: (id) => industries.push(id),
      onOpenCampaign: (id) => campaigns.push(id),
    });
    rtl.fireEvent.click(industryCards(container)[3]);
    rtl.fireEvent.click(
      container.querySelector('a[href="/discovery/campaigns/c2"]'),
    );
    assert.deepEqual(industries, ["furniture"]);
    assert.deepEqual(campaigns, ["c2"]);
    unmount();
  });
});
