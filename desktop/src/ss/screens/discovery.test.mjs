// DOM tests (jsdom + @testing-library/react) for the Discovery screens and the library parts they lean on. Each
// interaction the brief names is clicked and its callback payload is read, so removing the wiring fails a test.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, afterEach, before, mock, test } from "node:test";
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

const fixture = (name) =>
  JSON.parse(
    readFileSync(
      fileURLToPath(
        new URL(
          `../../../../ui-refs/fixtures/admin/${name}.json`,
          import.meta.url,
        ),
      ),
      "utf8",
    ),
  );

async function tools() {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  return { createElement, ...rtl };
}

/** Cards of the industry page: the groups named by their title (the sector chips group has no title id). */
const cards = (screen) =>
  screen
    .queryAllByRole("group")
    .filter((g) => g.hasAttribute("aria-labelledby"));

// ---- MediaCard: the onDetails wiring in the library ----

test("MediaCard: a plain click on Details calls onDetails with the click event, a Ctrl click does not", async () => {
  const { createElement, render, screen, fireEvent } = await tools();
  const { MediaCard } = await import("@signal-story/ui");
  const onDetails = mock.fn();
  render(
    createElement(MediaCard, {
      photo: null,
      title: "Sofa",
      selected: false,
      onSelect() {},
      detailsHref: "#details",
      onDetails,
    }),
  );
  const link = screen.getByRole("link", { name: "Details" });
  fireEvent.click(link, { ctrlKey: true });
  assert.equal(onDetails.mock.callCount(), 0);
  fireEvent.click(link);
  assert.equal(onDetails.mock.callCount(), 1);
  assert.equal(onDetails.mock.calls[0].arguments[0].type, "click");
});

test("MediaCard: without onDetails the Details link just follows its href", async () => {
  const { createElement, render, screen, fireEvent } = await tools();
  const { MediaCard } = await import("@signal-story/ui");
  render(
    createElement(MediaCard, {
      photo: null,
      title: "Sofa",
      selected: false,
      onSelect() {},
      detailsHref: "#details",
    }),
  );
  const link = screen.getByRole("link", { name: "Details" });
  assert.equal(link.getAttribute("href"), "#details");
  assert.equal(fireEvent.click(link), true, "not prevented");
});

// ---- SpritePhoto: the library crop of a sprite sheet ----

test("SpritePhoto draws one cell of a sheet as a decorative image", async () => {
  const { createElement, render, screen } = await tools();
  const { SpritePhoto } = await import("@signal-story/ui");
  const { container } = render(
    createElement(SpritePhoto, {
      sheet: "businessTypes",
      cell: { col: 4, row: 2 },
    }),
  );
  const img = container.querySelector("img");
  assert.ok(img, "an image");
  assert.equal(img.getAttribute("alt"), "");
  assert.equal(screen.queryAllByRole("img").length, 0, "decoration: no role");
  assert.equal(img.style.getPropertyValue("--sprite-col"), "4");
  assert.equal(img.style.getPropertyValue("--sprite-row"), "2");
  assert.equal(img.style.getPropertyValue("--sprite-columns"), "5");
});

// ---- Industry ----

async function industry(props = {}) {
  const t = await tools();
  const { DiscoveryIndustryScreen } = await import("./DiscoveryIndustry.tsx");
  const vm = props.vm ?? fixture("Industry");
  const view = t.render(
    t.createElement(DiscoveryIndustryScreen, { ...props, vm }),
  );
  return {
    ...t,
    vm,
    view,
    again: (next) =>
      view.rerender(
        t.createElement(DiscoveryIndustryScreen, { ...props, vm: next }),
      ),
  };
}

test("sector_chips_filter: a chip leaves the cards of its sector, All types brings them back", async () => {
  const { screen, fireEvent } = await industry();
  assert.equal(cards(screen).length, 15);
  assert.ok(screen.getByText("5 sectors, 15 business types"));
  const chip = screen.getByRole("button", { name: "Repair & upholstery" });
  fireEvent.click(chip);
  assert.equal(chip.getAttribute("aria-pressed"), "true");
  assert.equal(
    screen
      .getByRole("button", { name: "All types" })
      .getAttribute("aria-pressed"),
    "false",
  );
  const left = cards(screen);
  assert.equal(left.length, 1);
  assert.match(left[0].textContent, /Furniture & Upholstery Repair Businesses/);
  fireEvent.click(screen.getByRole("button", { name: "All types" }));
  assert.equal(cards(screen).length, 15);
});

test("search narrows the cards by name and by what people call the type", async () => {
  const { screen, fireEvent } = await industry();
  fireEvent.change(
    screen.getByRole("searchbox", { name: "Search business types" }),
    {
      target: { value: "mattress" },
    },
  );
  assert.equal(cards(screen).length, 1);
  fireEvent.change(
    screen.getByRole("searchbox", { name: "Search business types" }),
    {
      target: { value: "zzz" },
    },
  );
  assert.equal(cards(screen).length, 0);
  assert.ok(screen.getByText("No business types match."));
});

test("card_toggle: Select becomes Selected, the bottom line counts it and onToggleType gets the id", async () => {
  const onToggleType = mock.fn();
  const { screen, fireEvent, within } = await industry({ onToggleType });
  const bar = screen.getByTestId("selection-bar");
  assert.match(bar.textContent, /2 business types selected\./);
  const card = screen.getByRole("group", {
    name: "Bedroom furniture retailers",
  });
  fireEvent.click(within(card).getByRole("button", { name: "Select" }));
  assert.equal(
    within(card)
      .getByRole("button", { name: "Selected" })
      .getAttribute("aria-pressed"),
    "true",
  );
  assert.match(bar.textContent, /3 business types selected\./);
  assert.match(bar.textContent, /Bedroom furniture retailers/);
  assert.deepEqual(onToggleType.mock.calls.at(-1).arguments, [
    "bedroom-furniture-retailers",
    true,
  ]);
  fireEvent.click(within(card).getByRole("button", { name: "Selected" }));
  assert.match(bar.textContent, /2 business types selected\./);
  assert.deepEqual(onToggleType.mock.calls.at(-1).arguments, [
    "bedroom-furniture-retailers",
    false,
  ]);
});

test("the bottom line counts one type in the singular and disappears at none", async () => {
  const vm = fixture("Industry");
  vm.alsoSelected = [];
  const { screen, fireEvent, within } = await industry({ vm });
  const bar = screen.getByTestId("selection-bar");
  assert.match(bar.textContent, /^1 business type selected\./);
  const card = screen.getByRole("group", {
    name: "Furniture & Upholstery Repair Businesses",
  });
  fireEvent.click(within(card).getByRole("button", { name: "Selected" }));
  assert.equal(screen.queryByTestId("selection-bar"), null);
});

test("onDetails: a plain click gets the card id and the href is not followed, a Ctrl click is left to the browser", async () => {
  const onDetails = mock.fn();
  const { screen, fireEvent, within } = await industry({ onDetails });
  const link = within(
    screen.getByRole("group", { name: "Mattress retailers" }),
  ).getByRole("link", {
    name: "Details",
  });
  assert.equal(
    fireEvent.click(link, { ctrlKey: true }),
    true,
    "Ctrl click not prevented",
  );
  assert.equal(onDetails.mock.callCount(), 0);
  assert.equal(
    fireEvent.click(link),
    false,
    "the router handles it, so the hash link must not also navigate",
  );
  assert.deepEqual(
    onDetails.mock.calls.map((c) => c.arguments),
    [["mattress-retailers"]],
  );
});

test("without onDetails the Details link keeps its href", async () => {
  const { screen, fireEvent, within } = await industry();
  const link = within(
    screen.getByRole("group", { name: "Mattress retailers" }),
  ).getByRole("link", {
    name: "Details",
  });
  assert.equal(fireEvent.click(link), true);
});

test("the count in the bottom line and the ids onFind and onViewSelection send agree", async () => {
  const onFind = mock.fn();
  const onViewSelection = mock.fn();
  const { screen, fireEvent, within } = await industry({
    onFind,
    onViewSelection,
  });
  const card = screen.getByRole("group", { name: "Mattress retailers" });
  fireEvent.click(within(card).getByRole("button", { name: "Select" }));
  const bar = screen.getByTestId("selection-bar");
  const count = Number(
    /^(\d+) business types selected/.exec(bar.textContent)[1],
  );
  assert.equal(count, 3);
  const expected = [
    "furniture-upholstery-repair-businesses",
    "mattress-retailers",
    "joinery-custom-furniture-makers",
  ];
  const find = within(bar).getByRole("link", { name: "Find prospects" });
  assert.equal(
    fireEvent.click(find, { metaKey: true }),
    true,
    "Cmd click opens a new tab",
  );
  assert.equal(onFind.mock.callCount(), 0);
  assert.equal(fireEvent.click(find), false);
  const view = within(bar).getByRole("link", { name: "View selection" });
  assert.equal(fireEvent.click(view), false);
  assert.deepEqual(onFind.mock.calls[0].arguments, [expected]);
  assert.deepEqual(onViewSelection.mock.calls[0].arguments, [expected]);
  assert.equal(expected.length, count);
});

test("a new view model resets the selection, the filter and the search; no id that left the screen is sent", async () => {
  const onFind = mock.fn();
  const { screen, fireEvent, within, again, vm } = await industry({ onFind });
  fireEvent.click(screen.getByRole("button", { name: "Wholesale" }));
  const next = structuredClone(vm);
  next.types = vm.types.filter(
    (c) => c.id !== "furniture-upholstery-repair-businesses",
  );
  next.types.find((c) => c.id === "mattress-retailers").selected = true;
  next.alsoSelected = [];
  again(next);
  assert.equal(cards(screen).length, 14, "the filter is gone");
  const bar = screen.getByTestId("selection-bar");
  assert.equal(
    bar.firstChild.textContent,
    "1 business type selected. Mattress retailers",
  );
  fireEvent.click(within(bar).getByRole("link", { name: "Find prospects" }));
  assert.deepEqual(onFind.mock.calls[0].arguments, [["mattress-retailers"]]);
});

// ---- Type details ----

async function details(props = {}) {
  const t = await tools();
  const { TypeDetailsScreen } = await import("./TypeDetails.tsx");
  const vm = props.vm ?? fixture("TypeDetails");
  const view = t.render(t.createElement(TypeDetailsScreen, { ...props, vm }));
  const tagGroup = () =>
    t.screen.getByRole("group", {
      name: "Narrow the search. Pick up to 3 tags.",
    });
  return {
    ...t,
    vm,
    tagGroup,
    again: (next) =>
      view.rerender(t.createElement(TypeDetailsScreen, { ...props, vm: next })),
  };
}

const pressed = (group) =>
  [...group.querySelectorAll('button[aria-pressed="true"]')].map(
    (b) => b.textContent,
  );

test("three_tags_only: the 4th pick is ignored and the others show disabled", async () => {
  const onToggleTag = mock.fn();
  const { screen, fireEvent, tagGroup } = await details({ onToggleTag });
  assert.deepEqual(pressed(tagGroup()), [
    "Furniture repair",
    "Car seat reupholstery",
  ]);
  fireEvent.click(
    screen.getByRole("button", { name: "Leather furniture repair" }),
  );
  assert.equal(pressed(tagGroup()).length, 3);
  assert.deepEqual(onToggleTag.mock.calls.at(-1).arguments, [
    "Leather furniture repair",
    true,
  ]);
  const calls = onToggleTag.mock.callCount();
  const fourth = screen.getByRole("button", { name: "Foam replacement" });
  assert.equal(fourth.getAttribute("aria-disabled"), "true");
  fireEvent.click(fourth);
  assert.equal(fourth.getAttribute("aria-pressed"), "false");
  assert.equal(pressed(tagGroup()).length, 3);
  assert.equal(
    onToggleTag.mock.callCount(),
    calls,
    "no callback for an ignored pick",
  );
  // Dropping a pick frees a place.
  fireEvent.click(
    screen.getByRole("button", { name: "Car seat reupholstery" }),
  );
  assert.deepEqual(onToggleTag.mock.calls.at(-1).arguments, [
    "Car seat reupholstery",
    false,
  ]);
  assert.equal(fourth.getAttribute("aria-disabled"), null);
});

test("three_tags_only: Show all 60 reveals every tag and calls onShowAllTags", async () => {
  const onShowAllTags = mock.fn();
  const { screen, fireEvent, tagGroup } = await details({ onShowAllTags });
  assert.equal(
    tagGroup().querySelectorAll("button").length,
    10,
    "9 tags and Show all 60",
  );
  fireEvent.click(screen.getByRole("button", { name: "Show all 60" }));
  assert.equal(onShowAllTags.mock.callCount(), 1);
  assert.equal(tagGroup().querySelectorAll("button").length, 60);
});

test("Find prospects sends the picked tags; the router handles a plain click, a Cmd click opens a new tab", async () => {
  const onFind = mock.fn();
  const { screen, fireEvent } = await details({ onFind });
  fireEvent.click(screen.getByRole("button", { name: "Foam replacement" }));
  const find = screen.getByRole("link", { name: "Find prospects" });
  assert.equal(fireEvent.click(find, { metaKey: true }), true);
  assert.equal(onFind.mock.callCount(), 0);
  assert.equal(fireEvent.click(find), false);
  assert.deepEqual(onFind.mock.calls[0].arguments, [
    ["Furniture repair", "Car seat reupholstery", "Foam replacement"],
  ]);
});

test("Back to browsing, Find this type in and Also try call their handlers with the name", async () => {
  const onBack = mock.fn();
  const onIndustry = mock.fn();
  const onAlsoTry = mock.fn();
  const { screen, fireEvent } = await details({
    onBack,
    onIndustry,
    onAlsoTry,
  });
  assert.equal(
    fireEvent.click(screen.getByRole("link", { name: "Back to browsing" })),
    false,
  );
  assert.equal(onBack.mock.callCount(), 1);
  fireEvent.click(
    screen.getByRole("button", { name: "Repair & Personal Services" }),
  );
  assert.deepEqual(onIndustry.mock.calls[0].arguments, [
    "Repair & Personal Services",
  ]);
  fireEvent.click(
    screen.getByRole("button", { name: "Sofa & Couch Retailers" }),
  );
  assert.deepEqual(onAlsoTry.mock.calls[0].arguments, [
    "Sofa & Couch Retailers",
  ]);
});

test("a new view model resets the picks and Show all; a pick that left the tag list is dropped", async () => {
  const onFind = mock.fn();
  const { screen, fireEvent, tagGroup, again, vm } = await details({ onFind });
  fireEvent.click(screen.getByRole("button", { name: "Show all 60" }));
  const next = structuredClone(vm);
  next.tags = vm.tags.filter((tag) => tag !== "Car seat reupholstery");
  again(next);
  assert.deepEqual(pressed(tagGroup()), ["Furniture repair"]);
  assert.equal(
    tagGroup().querySelectorAll("button").length,
    10,
    "Show all is back, 9 tags and the button",
  );
  fireEvent.click(screen.getByRole("link", { name: "Find prospects" }));
  assert.deepEqual(onFind.mock.calls[0].arguments, [["Furniture repair"]]);
});
