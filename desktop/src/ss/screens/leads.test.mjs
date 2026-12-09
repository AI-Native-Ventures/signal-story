// Behaviour of the Leads list and Add lead screens (P2-T05): the stage tabs, the row action by state, the pager and the
// duplicate notice. The look is checked against the boards by `pnpm -C desktop test:screens`; this file checks what
// a person can do. Rendered in jsdom on the same fixtures the board check uses.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, describe, test } from "node:test";
import { fileURLToPath } from "node:url";

import { JSDOM } from "jsdom";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixture = (name) =>
  JSON.parse(
    readFileSync(
      path.resolve(here, "../../../../ui-refs/fixtures/admin", `${name}.json`),
      "utf8",
    ),
  );

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

let React;
let rtl;
let LeadsListScreen;
let AddLeadScreen;

before(async () => {
  Object.assign(globalThis, {
    document: dom.window.document,
    HTMLElement: dom.window.HTMLElement,
    IS_REACT_ACT_ENVIRONMENT: true,
    window: dom.window,
  });
  dom.window.matchMedia = () => ({
    matches: false,
    addEventListener() {},
    removeEventListener() {},
  });
  React = await import("react");
  rtl = await import("@testing-library/react");
  ({ LeadsListScreen } = await import("./LeadsList.tsx"));
  ({ AddLeadScreen } = await import("./AddLead.tsx"));
});

afterEach(() => rtl.cleanup());
after(() => dom.window.close());

const h = (...args) => React.createElement(...args);
const text = (el) => el.textContent.replace(/\s+/g, " ").trim();

describe("Leads list", () => {
  test("stage_tabs: eight stages with their counts, All stages selected", () => {
    const { container } = rtl.render(
      h(LeadsListScreen, { vm: fixture("LeadsList") }),
    );
    const chips = [...container.querySelectorAll("button[aria-pressed]")];
    assert.deepEqual(
      chips.map((chip) => [
        chip.firstChild.textContent,
        chip.lastChild.textContent,
      ]),
      [
        ["All stages", "1,120"],
        ["Not contacted", "32"],
        ["Offer sent", "890"],
        ["Said Build it", "31"],
        ["Preview sent", "53"],
        ["With an entrepreneur", "14"],
        ["Paying", "42"],
        ["Lost", "58"],
      ],
    );
    assert.deepEqual(
      chips.map((chip) => chip.getAttribute("aria-pressed")),
      ["true", "false", "false", "false", "false", "false", "false", "false"],
    );
  });

  test("stage_tabs: pressing a stage reports it, and the page tabs report theirs", () => {
    const filters = [];
    const tabs = [];
    const { container } = rtl.render(
      h(LeadsListScreen, {
        vm: fixture("LeadsList"),
        onFilter: (stage) => filters.push(stage),
        onTab: (tab) => tabs.push(tab),
      }),
    );
    const chip = (label) =>
      [...container.querySelectorAll("button[aria-pressed]")].find(
        (c) => c.firstChild.textContent === label,
      );
    rtl.fireEvent.click(chip("Paying"));
    rtl.fireEvent.click(chip("Said Build it"));
    assert.deepEqual(filters, ["paying", "saidBuildIt"]);
    rtl.fireEvent.click(rtl.within(container).getByText("Campaigns"));
    assert.deepEqual(tabs, ["campaigns"]);
    const current = container.querySelector(
      '.ss-underline-tabs [aria-current="page"]',
    );
    assert.equal(text(current), "Leads");
  });

  test("row_action_by_state: each row shows the action its state gives, and reports it", () => {
    const vm = fixture("LeadsList");
    const calls = [];
    const { container } = rtl.render(
      h(LeadsListScreen, {
        vm,
        onRow: (id, action) => calls.push([id, action]),
      }),
    );
    const rows = [...container.querySelectorAll("tbody tr")];
    const labels = rows.map((row) => text(row.querySelector("button")));
    assert.deepEqual(labels, [
      "Open chat",
      "Open chat",
      "Review lead",
      "Open chat",
      "View batch",
      "Review lead",
      "Open client",
      "Review lead",
    ]);
    // Replied -> Open chat, In batch -> View batch, Paying -> Open client.
    const byName = (name) =>
      rows.find((row) => text(row).includes(name)).querySelector("button");
    assert.equal(text(byName("Bravo Upholstery")), "Open chat");
    assert.equal(text(byName("Sunrise Upholstery")), "View batch");
    assert.equal(text(byName("Tembisa Spares")), "Open client");
    assert.equal(text(byName("Ace Tyres")), "Review lead");
    rtl.fireEvent.click(byName("Sunrise Upholstery"));
    rtl.fireEvent.click(byName("Tembisa Spares"));
    assert.deepEqual(calls, [
      ["sunrise-upholstery", "batch"],
      ["tembisa-spares", "client"],
    ]);
  });

  test("row_action_by_state: every action has its own words", () => {
    const base = fixture("LeadsList");
    const words = {
      chat: "Open chat",
      batch: "View batch",
      client: "Open client",
      review: "Review lead",
    };
    for (const [action, label] of Object.entries(words)) {
      const vm = { ...base, rows: [{ ...base.rows[0], action }] };
      const { container, unmount } = rtl.render(h(LeadsListScreen, { vm }));
      assert.equal(text(container.querySelector("tbody button")), label);
      unmount();
    }
  });

  test("pager: '1 to 8 of 1,120', Previous disabled on the first page", () => {
    const pages = [];
    const { container } = rtl.render(
      h(LeadsListScreen, {
        vm: fixture("LeadsList"),
        onPage: (direction) => pages.push(direction),
      }),
    );
    assert.match(text(container), /1 to 8 of 1,120/);
    const previous = rtl
      .within(container)
      .getByText("Previous")
      .closest("button");
    const next = rtl.within(container).getByText("Next").closest("button");
    assert.equal(previous.getAttribute("aria-disabled"), "true");
    assert.equal(next.getAttribute("aria-disabled"), null);
    rtl.fireEvent.click(previous);
    assert.deepEqual(pages, []);
    rtl.fireEvent.click(next);
    assert.deepEqual(pages, ["next"]);
  });

  test("pager: on a later page Previous works and the range moves", () => {
    const pages = [];
    const vm = {
      ...fixture("LeadsList"),
      page: { from: 9, to: 16, total: 1120, hasPrevious: true, hasNext: true },
    };
    const { container } = rtl.render(
      h(LeadsListScreen, { vm, onPage: (d) => pages.push(d) }),
    );
    assert.match(text(container), /9 to 16 of 1,120/);
    rtl.fireEvent.click(rtl.within(container).getByText("Previous"));
    assert.deepEqual(pages, ["previous"]);
  });

  test("search: typing shows at once and is reported; a new vm search text replaces what was typed", () => {
    const typed = [];
    const vm = fixture("LeadsList");
    const { container, rerender } = rtl.render(
      h(LeadsListScreen, { vm, onSearch: (value) => typed.push(value) }),
    );
    const box = container.querySelector('input[type="search"]');
    rtl.fireEvent.change(box, { target: { value: "bravo" } });
    assert.deepEqual(typed, ["bravo"]);
    assert.equal(box.value, "bravo");
    // The same vm again keeps what was typed.
    rerender(h(LeadsListScreen, { vm: { ...vm }, onSearch: () => undefined }));
    assert.equal(box.value, "bravo");
    // A changed vm search text wins.
    rerender(
      h(LeadsListScreen, {
        vm: { ...vm, search: "tyres" },
        onSearch: () => undefined,
      }),
    );
    assert.equal(box.value, "tyres");
  });

  test("filters: each dropdown reports which one was pressed", () => {
    const opened = [];
    const { container } = rtl.render(
      h(LeadsListScreen, {
        vm: fixture("LeadsList"),
        onOpenFilter: (filter) => opened.push(filter),
      }),
    );
    const view = rtl.within(container);
    rtl.fireEvent.click(view.getByText("Any WhatsApp status"));
    rtl.fireEvent.click(view.getByText("Any campaign"));
    rtl.fireEvent.click(view.getByText("Any location"));
    assert.deepEqual(opened, ["whatsapp", "campaign", "location"]);
  });

  test("filters: a chosen value replaces the Any text", () => {
    const vm = {
      ...fixture("LeadsList"),
      filters: {
        whatsapp: "Replied",
        campaign: "Upholsterers",
        location: "Soweto",
      },
    };
    const { container } = rtl.render(h(LeadsListScreen, { vm }));
    const buttons = [
      ...container.querySelectorAll("button[aria-haspopup]"),
    ].map(text);
    assert.deepEqual(buttons, ["Replied", "Upholsterers", "Soweto"]);
  });

  test("row: the business link reviews the lead on a plain click and is left to the browser on Cmd-click", () => {
    const calls = [];
    const { container } = rtl.render(
      h(LeadsListScreen, {
        vm: fixture("LeadsList"),
        onRow: (id, action) => calls.push([id, action]),
      }),
    );
    const link = [...container.querySelectorAll("tbody a")].find((a) =>
      text(a).includes("Ace Tyres"),
    );
    rtl.fireEvent.click(link);
    rtl.fireEvent.click(link, { metaKey: true });
    assert.deepEqual(calls, [["ace-tyres", "review"]]);
  });

  test("plan: money is grouped like the counts", () => {
    const base = fixture("LeadsList");
    const vm = { ...base, rows: [{ ...base.rows[0], planMonth: 1500 }] };
    const { container } = rtl.render(h(LeadsListScreen, { vm }));
    assert.match(text(container.querySelector("tbody tr")), /R1,500/);
  });
});

describe("Add lead", () => {
  test("duplicate_notice: the notice shows and Add lead is disabled", () => {
    const submits = [];
    const opened = [];
    const { container } = rtl.render(
      h(AddLeadScreen, {
        vm: fixture("AddLead"),
        onSubmit: (draft) => submits.push(draft),
        onOpenExisting: (id) => opened.push(id),
      }),
    );
    const view = rtl.within(container);
    assert.ok(view.getByText("This business already exists in Leads."));
    const submit = view.getByRole("button", { name: "Add lead" });
    assert.equal(submit.getAttribute("aria-disabled"), "true");
    rtl.fireEvent.click(submit);
    assert.deepEqual(submits, []);
    rtl.fireEvent.click(view.getByText("Open the existing record"));
    assert.deepEqual(opened, ["bravo-upholstery"]);
  });

  test("duplicate_notice: with no duplicate there is no notice and Add lead sends the draft", () => {
    const submits = [];
    const vm = { ...fixture("AddLead") };
    delete vm.duplicate;
    const { container } = rtl.render(
      h(AddLeadScreen, { vm, onSubmit: (draft) => submits.push(draft) }),
    );
    const view = rtl.within(container);
    assert.equal(
      view.queryByText("This business already exists in Leads."),
      null,
    );
    assert.equal(view.queryByText("Open the existing record"), null);
    rtl.fireEvent.change(view.getByLabelText(/^Email/), {
      target: { value: "vusi@example.test" },
    });
    const submit = view.getByRole("button", { name: "Add lead" });
    assert.equal(submit.getAttribute("aria-disabled"), null);
    rtl.fireEvent.click(submit);
    assert.deepEqual(submits, [
      {
        businessName: "Bravo Upholstery",
        contactName: "Vusi",
        whatsapp: "071 555 0133",
        email: "vusi@example.test",
        website: "",
        industry: "Upholstery",
        location: "Soweto",
      },
    ]);
  });

  test("the two optional fields say so", () => {
    const { container } = rtl.render(
      h(AddLeadScreen, { vm: fixture("AddLead") }),
    );
    const labels = [...container.querySelectorAll("label")].map(text);
    assert.deepEqual(labels, [
      "Business name",
      "Contact name",
      "WhatsApp number",
      "Email Optional",
      "Website Optional",
      "Industry",
      "Location",
    ]);
  });

  test("cancel: reports on a plain click and is left to the browser on Cmd-click", () => {
    let cancelled = 0;
    const { container } = rtl.render(
      h(AddLeadScreen, {
        vm: fixture("AddLead"),
        onCancel: () => {
          cancelled += 1;
        },
      }),
    );
    const cancel = rtl.within(container).getByText("Cancel");
    rtl.fireEvent.click(cancel);
    rtl.fireEvent.click(cancel, { metaKey: true });
    assert.equal(cancelled, 1);
  });

  test("draft: typing shows at once; a new vm draft replaces it, the same draft keeps it", () => {
    const vm = fixture("AddLead");
    const { container, rerender } = rtl.render(h(AddLeadScreen, { vm }));
    const name = rtl.within(container).getByLabelText("Business name");
    rtl.fireEvent.change(name, { target: { value: "Bravo Upholstery Co" } });
    assert.equal(name.value, "Bravo Upholstery Co");
    rerender(h(AddLeadScreen, { vm: { ...vm, draft: { ...vm.draft } } }));
    assert.equal(name.value, "Bravo Upholstery Co");
    rerender(
      h(AddLeadScreen, {
        vm: { ...vm, draft: { ...vm.draft, businessName: "Kasi Coals" } },
      }),
    );
    assert.equal(name.value, "Kasi Coals");
  });
});
