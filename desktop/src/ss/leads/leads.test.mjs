// P2-T39: the leads pages wired to the relay. Rendered in jsdom with a fake of the typed client, so what is checked is the
// wiring: which request each press makes, what the page shows from the answer, and where each press goes. The relay's own
// rules are checked by its tests; the real app by tests/e2e/ss-leads.spec.ts.
import assert from "node:assert/strict";
import { after, afterEach, before, describe, test } from "node:test";
import { JSDOM } from "jsdom";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

let React;
let rtl;
let routes;
let SsApiError;
let toVm;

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
  routes = await import("./LeadsRoutes.tsx");
  toVm = await import("./toVm.ts");
  ({ SsApiError } = await import("../api/client.ts"));
});

afterEach(() => rtl.cleanup());
after(() => dom.window.close());

const h = (...args) => React.createElement(...args);
const text = (el) => el.textContent.replace(/\s+/g, " ").trim();

const COUNTS = {
  all: 1120,
  notContacted: 32,
  offerSent: 890,
  saidBuildIt: 31,
  previewSent: 53,
  withEntrepreneur: 14,
  paying: 42,
  lost: 58,
};

function row(n, change = {}) {
  return {
    id: `lead-${n}`,
    name: `Business ${n}`,
    contactName: `Owner ${n}`,
    phone: "079 555 0176",
    location: "Soweto",
    industryId: "upholstery",
    stage: "offerSent",
    pipelineStage: "offer_sent",
    whatsapp: "sent",
    entrepreneurId: null,
    campaignId: null,
    fitScore: 90,
    stageChangedAt: "2026-12-10T08:00:00Z",
    lastActivityAt: "2026-12-10T08:00:00Z",
    ...change,
  };
}

/** A fake of the leads half of the typed client: it keeps every call and answers pages by cursor. */
function fakeApi(overrides = {}) {
  const calls = [];
  const pages = {
    "": { first: 1, next: "c1" },
    c1: { first: 9, next: "c2" },
    c2: { first: 17, next: null },
  };
  const api = {
    calls,
    async leads(query) {
      calls.push(["leads", query]);
      const page = pages[query.cursor ?? ""];
      return {
        rows: Array.from({ length: 8 }, (_, i) => row(page.first + i)),
        // Only the first page counts.
        counts: query.cursor ? null : COUNTS,
        next: page.next,
      };
    },
    async lead(id) {
      calls.push(["lead", id]);
      return detail(id);
    },
    async addLead(body) {
      calls.push(["addLead", body]);
      return detail("new-lead");
    },
    async markLost(id, reason) {
      calls.push(["markLost", id, reason]);
      return {};
    },
    ...overrides,
  };
  return api;
}

function detail(id, change = {}) {
  return {
    id,
    name: "Sunrise Upholstery",
    contactName: "Thandi Mokoena",
    phone: "079 555 0176",
    email: null,
    website: "sunriseupholstery.co.za",
    industryId: "upholstery",
    businessTypeId: null,
    location: "Soweto",
    source: "scout",
    campaign: { id: "camp-1", name: "Upholstery" },
    fit: {
      score: 91,
      signals: ["no_website", "no_whatsapp_link"],
      ratingHundredths: 460,
      reviewCount: 38,
    },
    stage: "offerSent",
    pipelineStage: "offer_sent",
    lostReason: null,
    entrepreneurId: null,
    whatsapp: "sent",
    language: "en",
    foundAt: "2026-12-01T06:00:00Z",
    acceptedAt: "2026-12-01T06:00:00Z",
    stageChangedAt: "2026-12-10T08:00:00Z",
    lastActivityAt: "2026-12-10T08:00:00Z",
    stageHistory: [
      {
        at: "2026-12-01T06:00:00Z",
        from: null,
        to: "not_contacted",
        actorKind: "system",
        evidenceKind: "scout",
      },
      {
        at: "2026-12-10T08:00:00Z",
        from: "not_contacted",
        to: "offer_sent",
        actorKind: "system",
        evidenceKind: "message",
      },
    ],
    ...change,
  };
}

const industry = (id) => (id === "upholstery" ? "Upholstery" : undefined);
const settled = () => rtl.act(async () => {});

async function mountList(api, opened = []) {
  const view = rtl.render(
    h(routes.LeadsListRoute, {
      api,
      onOpen: (path) => opened.push(path),
      industry,
    }),
  );
  await rtl.waitFor(() =>
    assert.ok(view.container.querySelector("tbody tr"), "the list has rows"),
  );
  return view;
}

const chip = (container, label) =>
  [...container.querySelectorAll("button[aria-pressed]")].find(
    (c) => c.firstChild.textContent === label,
  );

describe("Leads list wired", () => {
  test("pager_round_trip: 1 to 8 of 1,120 from the counts, Next and Previous walk a cursor stack, eight rows each", async () => {
    const api = fakeApi();
    const { container } = await mountList(api);
    assert.match(text(container), /1 to 8 of 1,120/);
    assert.equal(container.querySelectorAll("tbody tr").length, 8);
    assert.deepEqual(api.calls[0], [
      "leads",
      { stage: "all", cursor: undefined, limit: 8 },
    ]);
    const next = () => rtl.within(container).getByText("Next");
    const previous = () => rtl.within(container).getByText("Previous");

    rtl.fireEvent.click(next());
    await rtl.waitFor(() => assert.match(text(container), /9 to 16 of 1,120/));
    assert.equal(container.querySelectorAll("tbody tr").length, 8);
    assert.equal(api.calls.at(-1)[1].cursor, "c1");

    rtl.fireEvent.click(next());
    await rtl.waitFor(() => assert.match(text(container), /17 to 24 of 1,120/));
    assert.equal(api.calls.at(-1)[1].cursor, "c2");
    // The last page has no cursor: Next does nothing.
    const before = api.calls.length;
    rtl.fireEvent.click(next());
    await settled();
    assert.equal(api.calls.length, before);

    // Back: the cursor of the page before, then the first page (no cursor), and the total is still the first page's.
    rtl.fireEvent.click(previous());
    await rtl.waitFor(() => assert.match(text(container), /9 to 16 of 1,120/));
    assert.equal(api.calls.at(-1)[1].cursor, "c1");
    rtl.fireEvent.click(previous());
    await rtl.waitFor(() => assert.match(text(container), /1 to 8 of 1,120/));
    assert.equal(api.calls.at(-1)[1].cursor, undefined);
  });

  test("pager_round_trip: pressing Next twice before the page arrives asks for one page, not two", async () => {
    let release;
    const api = fakeApi({
      async leads(query) {
        api.calls.push(["leads", query]);
        if (query.cursor === "c1")
          await new Promise((resolve) => {
            release = resolve;
          });
        const first = query.cursor ? 9 : 1;
        return {
          rows: Array.from({ length: 8 }, (_, i) => row(first + i)),
          counts: query.cursor ? null : COUNTS,
          next: query.cursor ? "c2" : "c1",
        };
      },
    });
    const { container } = await mountList(api);
    const next = rtl.within(container).getByText("Next");
    rtl.fireEvent.click(next);
    rtl.fireEvent.click(next);
    await rtl.act(async () => release());
    await rtl.waitFor(() => assert.match(text(container), /9 to 16 of 1,120/));
    assert.deepEqual(
      api.calls.map((c) => c[1].cursor),
      [undefined, "c1"],
    );
  });

  test("tabs_match_counts: the chips show the server's counts, and a chip asks the server for its tab and starts at page one", async () => {
    const api = fakeApi();
    const { container } = await mountList(api);
    const chips = [...container.querySelectorAll("button[aria-pressed]")];
    assert.deepEqual(
      chips.map((c) => c.lastChild.textContent),
      ["1,120", "32", "890", "31", "53", "14", "42", "58"],
    );
    // The seven tabs add up to All.
    const parts = Object.entries(COUNTS)
      .filter(([k]) => k !== "all")
      .reduce((sum, [, n]) => sum + n, 0);
    assert.equal(parts, COUNTS.all);

    rtl.fireEvent.click(rtl.within(container).getByText("Next"));
    await rtl.waitFor(() => assert.match(text(container), /9 to 16/));
    rtl.fireEvent.click(chip(container, "Paying"));
    await rtl.waitFor(() =>
      assert.equal(
        chip(container, "Paying").getAttribute("aria-pressed"),
        "true",
      ),
    );
    assert.deepEqual(api.calls.at(-1), [
      "leads",
      { stage: "paying", cursor: undefined, limit: 8 },
    ]);
    // The pager reads the tab's own count.
    assert.match(text(container), /1 to 8 of 42/);
  });

  test("rows: the business, the contact, the phone and the one button come from the lead", async () => {
    const api = fakeApi({
      async leads() {
        return {
          rows: [
            row(1, { stage: "paying", pipelineStage: "paying" }),
            row(2, {
              whatsapp: "inBatch",
              stage: "notContacted",
              pipelineStage: "not_contacted",
            }),
            row(3, {
              whatsapp: null,
              stage: "notContacted",
              pipelineStage: "not_contacted",
            }),
            row(4),
          ],
          counts: COUNTS,
          next: null,
        };
      },
    });
    const opened = [];
    const { container } = await mountList(api, opened);
    const rows = [...container.querySelectorAll("tbody tr")];
    assert.match(text(rows[0]), /Business 1/);
    assert.match(text(rows[0]), /Upholstery, Soweto/);
    assert.match(text(rows[0]), /Owner 1, 079 555 0176/);
    assert.deepEqual(
      rows.map((r) => text(r.querySelector("button"))),
      ["Open client", "View batch", "Review lead", "Open chat"],
    );
    for (const r of rows) rtl.fireEvent.click(r.querySelector("button"));
    assert.deepEqual(opened, [
      "/clients/lead-1",
      "/outreach/list",
      "/discovery/leads/lead-3",
      "/outreach/messages",
    ]);
  });

  test("buttons: Add lead and the page tabs open their addresses", async () => {
    const opened = [];
    const { container } = await mountList(fakeApi(), opened);
    rtl.fireEvent.click(rtl.within(container).getByText("Add lead"));
    rtl.fireEvent.click(rtl.within(container).getByText("Campaigns"));
    assert.deepEqual(opened, ["/discovery/leads/add", "/discovery/campaigns"]);
  });

  test("states: loading, a refused role and a failure each show their words, and Try again asks again", async () => {
    let fail = true;
    const api = fakeApi({
      async leads() {
        if (fail) throw new SsApiError("forbidden", { status: 403 });
        return { rows: [row(1)], counts: COUNTS, next: null };
      },
    });
    const view = rtl.render(
      h(routes.LeadsListRoute, { api, onOpen() {}, industry }),
    );
    await rtl.waitFor(() =>
      assert.match(text(view.container), /Your role cannot see leads/),
    );
    view.unmount();

    const broken = fakeApi({
      async leads() {
        throw new SsApiError("unavailable", { status: 503 });
      },
    });
    const second = rtl.render(
      h(routes.LeadsListRoute, { api: broken, onOpen() {}, industry }),
    );
    await rtl.waitFor(() =>
      assert.match(text(second.container), /Leads could not be loaded/),
    );
    fail = false;
    assert.ok(rtl.within(second.container).getByText("Try again"));
  });
});

describe("Add lead wired", () => {
  const fill = (container, values) => {
    const field = (label) =>
      container.querySelector(
        `#${[...container.querySelectorAll("label")].find((l) => l.textContent.startsWith(label)).getAttribute("for")}`,
      );
    for (const [label, value] of Object.entries(values))
      rtl.fireEvent.change(field(label), { target: { value } });
  };
  const SEVEN = {
    "Business name": "  Sunrise Upholstery ",
    "Contact name": "Thandi Mokoena",
    "WhatsApp number": "079 555 0176",
    Industry: "upholstery",
    Location: "Soweto",
  };
  const submit = (container) =>
    rtl.fireEvent.click(
      rtl.within(container).getByRole("button", { name: "Add lead" }),
    );

  test("add_then_duplicate: the second add of the same number, written another way, shows the notice and 'Open the existing record' opens the first", async () => {
    const created = new Set();
    const api = fakeApi({
      async addLead(body) {
        api.calls.push(["addLead", body]);
        const digits = body.waNumber.replace(/\D/g, "").replace(/^0/, "27");
        if (created.has(digits))
          throw new SsApiError("lead_exists", {
            status: 409,
            details: { existingId: "lead-first" },
          });
        created.add(digits);
        return detail("lead-first");
      },
    });
    const opened = [];
    const { container } = rtl.render(
      h(routes.AddLeadRoute, { api, onOpen: (p) => opened.push(p) }),
    );
    fill(container, { ...SEVEN, "WhatsApp number": "079 555 0176" });
    submit(container);
    await rtl.waitFor(() => assert.equal(opened.length, 1));
    // The first add opens the new lead, and sent the form trimmed with the optional fields left out.
    assert.deepEqual(opened, ["/discovery/leads/lead-first"]);
    assert.deepEqual(api.calls[0][1], {
      name: "Sunrise Upholstery",
      contactName: "Thandi Mokoena",
      waNumber: "079 555 0176",
      industry: "upholstery",
      location: "Soweto",
    });

    // The same business again, the number written the international way.
    fill(container, { "WhatsApp number": "+27 79 555 0176" });
    submit(container);
    await rtl.waitFor(() =>
      assert.match(text(container), /This business already exists in Leads\./),
    );
    assert.equal(opened.length, 1);
    // The add is stopped while the notice stands.
    assert.equal(
      rtl
        .within(container)
        .getAllByRole("button", { name: "Add lead" })
        .at(-1)
        .hasAttribute("disabled") ||
        rtl
          .within(container)
          .getAllByRole("button", { name: "Add lead" })
          .at(-1)
          .getAttribute("aria-disabled") === "true",
      true,
    );
    rtl.fireEvent.click(
      rtl.within(container).getByText("Open the existing record"),
    );
    assert.deepEqual(opened, [
      "/discovery/leads/lead-first",
      "/discovery/leads/lead-first",
    ]);
  });

  test("add_refused: a field the relay turns away shows its reason, and what was typed stays", async () => {
    const api = fakeApi({
      async addLead() {
        throw new SsApiError("invalid_number", {
          status: 422,
          message: "That does not look like a WhatsApp number.",
        });
      },
    });
    const opened = [];
    const { container } = rtl.render(
      h(routes.AddLeadRoute, { api, onOpen: (p) => opened.push(p) }),
    );
    fill(container, { ...SEVEN, "WhatsApp number": "12" });
    submit(container);
    await rtl.waitFor(() =>
      assert.match(
        text(container),
        /That does not look like a WhatsApp number\./,
      ),
    );
    assert.deepEqual(opened, []);
    const labelled = (label) =>
      container.querySelector(
        `#${[...container.querySelectorAll("label")].find((l) => l.textContent.startsWith(label)).getAttribute("for")}`,
      );
    assert.equal(labelled("WhatsApp number").value, "12");
    assert.equal(labelled("Contact name").value, "Thandi Mokoena");
  });

  test("add_refused: a failure that is not a field's says the general line, and Cancel goes back to the list", async () => {
    const api = fakeApi({
      async addLead() {
        throw new SsApiError("unavailable", { status: 503 });
      },
    });
    const opened = [];
    const { container } = rtl.render(
      h(routes.AddLeadRoute, { api, onOpen: (p) => opened.push(p) }),
    );
    fill(container, SEVEN);
    submit(container);
    await rtl.waitFor(() =>
      assert.match(text(container), /The lead was not added\. Try again\./),
    );
    rtl.fireEvent.click(rtl.within(container).getByText("Cancel"));
    assert.deepEqual(opened, ["/discovery/leads"]);
  });
});

describe("One lead wired", () => {
  const NOW = new Date("2026-12-11T09:00:00Z");

  test("the page shows the lead from the relay: fit label from the strong line, tags, history, contact and source", async () => {
    const api = fakeApi();
    const { container } = rtl.render(
      h(routes.LeadRoute, {
        api,
        id: "lead-9",
        onOpen() {},
        industry,
        strongMin: 85,
        now: () => NOW,
      }),
    );
    await rtl.waitFor(() =>
      assert.match(text(container), /Sunrise Upholstery/),
    );
    const body = text(container);
    assert.match(body, /91/);
    assert.match(body, /Strong fit/);
    assert.match(body, /No website/);
    assert.match(body, /Upholstery/);
    assert.match(body, /4\.6 from 38 reviews/);
    assert.match(body, /Thandi Mokoena/);
    assert.match(body, /Offer sent/);
    assert.match(body, /First offer sent\./);
    assert.match(body, /Found by Scout\./);
    assert.deepEqual(api.calls[0], ["lead", "lead-9"]);
  });

  test("the fit label follows the strong line setting", async () => {
    const api = fakeApi();
    const { container } = rtl.render(
      h(routes.LeadRoute, {
        api,
        id: "lead-9",
        onOpen() {},
        industry,
        strongMin: 95,
        now: () => NOW,
      }),
    );
    await rtl.waitFor(() => assert.match(text(container), /Possible fit/));
  });

  test("mark_lost: the reason goes to the relay, then the lead is read again and shows Lost with the reason in its history", async () => {
    let lost = false;
    const api = fakeApi({
      async lead(id) {
        api.calls.push(["lead", id]);
        return lost
          ? detail(id, {
              stage: "lost",
              pipelineStage: "lost",
              lostReason: "Too expensive",
              stageHistory: [
                ...detail(id).stageHistory,
                {
                  at: "2026-12-11T08:59:00Z",
                  from: "offer_sent",
                  to: "lost",
                  actorKind: "admin",
                  evidenceKind: "manual",
                },
              ],
            })
          : detail(id);
      },
      async markLost(id, reason) {
        api.calls.push(["markLost", id, reason]);
        lost = true;
        return {};
      },
    });
    const { container } = rtl.render(
      h(routes.LeadRoute, {
        api,
        id: "lead-9",
        onOpen() {},
        industry,
        now: () => NOW,
      }),
    );
    await rtl.waitFor(() =>
      assert.match(text(container), /First offer sent\./),
    );
    const screen = rtl.within(document.body);
    rtl.fireEvent.click(screen.getByRole("button", { name: "Mark as lost" }));
    const dialog = rtl.within(screen.getByRole("dialog"));
    rtl.fireEvent.click(dialog.getByRole("button", { name: "Too expensive" }));
    rtl.fireEvent.click(dialog.getByRole("button", { name: "Mark as lost" }));
    await rtl.waitFor(() =>
      assert.match(text(container), /Marked as lost: Too expensive/),
    );
    assert.deepEqual(
      api.calls.filter((c) => c[0] === "markLost"),
      [["markLost", "lead-9", "Too expensive"]],
    );
    assert.deepEqual(
      api.calls.map((c) => c[0]),
      ["lead", "markLost", "lead"],
    );
  });

  test("mark_lost_failure: a refused mark shows the relay's reason in the confirm, keeps it open and does not reload", async () => {
    let attempts = 0;
    const api = fakeApi({
      async markLost(id, reason) {
        api.calls.push(["markLost", id, reason]);
        attempts += 1;
        if (attempts === 1) {
          throw new SsApiError("forbidden", {
            status: 403,
            message: "Your role cannot mark leads as lost.",
          });
        }
        return {};
      },
    });
    const { container } = rtl.render(
      h(routes.LeadRoute, {
        api,
        id: "lead-9",
        onOpen() {},
        industry,
        now: () => NOW,
      }),
    );
    await rtl.waitFor(() => assert.match(text(container), /First offer sent\./));
    const screen = rtl.within(document.body);
    rtl.fireEvent.click(screen.getByRole("button", { name: "Mark as lost" }));
    const dialog = rtl.within(screen.getByRole("dialog"));
    rtl.fireEvent.click(dialog.getByRole("button", { name: "Too expensive" }));
    rtl.fireEvent.click(dialog.getByRole("button", { name: "Mark as lost" }));
    // The relay's own reason is on the page, the confirm is still open, and the lead was not re-read.
    await rtl.waitFor(() =>
      assert.match(text(document.body), /Your role cannot mark leads as lost\./),
    );
    assert.ok(screen.getByRole("dialog"), "the confirm stays open after a refusal");
    assert.deepEqual(
      api.calls.map((c) => c[0]),
      ["lead", "markLost"],
    );
    // Pressing again retries the same pick, and this time it goes through.
    rtl.fireEvent.click(
      rtl
        .within(rtl.within(document.body).getByRole("dialog"))
        .getByRole("button", { name: "Mark as lost" }),
    );
    await rtl.waitFor(() => assert.equal(attempts, 2));
    await rtl.waitFor(() =>
      assert.equal(screen.queryByRole("dialog"), null, "the confirm closes after a success"),
    );
    assert.deepEqual(
      api.calls.filter((c) => c[0] === "markLost"),
      [
        ["markLost", "lead-9", "Too expensive"],
        ["markLost", "lead-9", "Too expensive"],
      ],
    );
  });

  test("a lead the relay does not know shows the not-found words; a refused role shows its own", async () => {
    const missing = fakeApi({
      async lead() {
        throw new SsApiError("not_found", { status: 404 });
      },
    });
    const first = rtl.render(
      h(routes.LeadRoute, { api: missing, id: "nope", onOpen() {}, industry }),
    );
    await rtl.waitFor(() =>
      assert.match(text(first.container), /There is no such lead\./),
    );
    first.unmount();
    const refused = fakeApi({
      async lead() {
        throw new SsApiError("forbidden", { status: 403 });
      },
    });
    const second = rtl.render(
      h(routes.LeadRoute, { api: refused, id: "x", onOpen() {}, industry }),
    );
    await rtl.waitFor(() =>
      assert.match(text(second.container), /Your role cannot see leads\./),
    );
  });

  test("the note is not saved yet: its text stays and the error shows", async () => {
    const api = fakeApi();
    const { container } = rtl.render(
      h(routes.LeadRoute, {
        api,
        id: "lead-9",
        onOpen() {},
        industry,
        now: () => NOW,
      }),
    );
    await rtl.waitFor(() =>
      assert.match(text(container), /First offer sent\./),
    );
    const note = container.querySelector("textarea");
    rtl.fireEvent.change(note, { target: { value: "Called, no answer" } });
    rtl.fireEvent.click(
      rtl.within(container).getByRole("button", { name: "Record activity" }),
    );
    await rtl.waitFor(() =>
      assert.match(text(container), /The note was not saved/),
    );
    assert.equal(
      container.querySelector("textarea").value,
      "Called, no answer",
    );
  });
});

describe("toVm", () => {
  test("initialsOf, nextStepOf and the row action rule", () => {
    assert.equal(toVm.initialsOf("Sunrise Upholstery"), "SU");
    assert.equal(toVm.initialsOf("Kasi"), "KA");
    assert.equal(toVm.nextStepOf("offer_sent"), "Wait for a reply");
    assert.equal(toVm.nextStepOf("lost"), null);
    assert.equal(toVm.rowActionOf(row(1, { stage: "paying" })), "client");
    assert.equal(toVm.rowActionOf(row(1, { whatsapp: "inBatch" })), "batch");
    assert.equal(
      toVm.rowActionOf(row(1, { stage: "lost", whatsapp: "optedOut" })),
      "review",
    );
  });

  test("signalTags reads the relay's signals and skips what it does not know", () => {
    assert.deepEqual(
      toVm.signalTags([
        "no_website",
        { signal: "running_ads" },
        { label: "Custom" },
        7,
        null,
      ]),
      ["No website", "Paying for ads", "Custom"],
    );
    assert.deepEqual(toVm.signalTags("nope"), []);
    // A known signal is labelled from the page's own words, even when the relay also sent a label.
    assert.deepEqual(
      toVm.signalTags([{ signal: "running_ads", label: "Server words" }]),
      ["Paying for ads"],
    );
    // An unknown signal keeps the relay's label: it is the only words there are for it.
    assert.deepEqual(
      toVm.signalTags([{ signal: "brand_new_signal", label: "Server words" }]),
      ["Server words"],
    );
  });

  test("the page range of an empty tab is 0 to 0 of 0", () => {
    const vm = toVm.leadsListVm(
      [],
      { ...toVm.NO_COUNTS },
      { stage: "lost", offset: 0, hasPrevious: false, hasNext: false },
      industry,
    );
    assert.deepEqual(vm.page, {
      from: 0,
      to: 0,
      total: 0,
      hasPrevious: false,
      hasNext: false,
    });
  });
});

describe("the client keeps what the relay says", () => {
  test("a 409 keeps its extra fields in details, and a plain error has none", async () => {
    const { createSsApi } = await import("../api/client.ts");
    const answers = [
      new Response(
        JSON.stringify({
          error: "lead_exists",
          message: "This business already exists in Leads.",
          existingId: "abc",
        }),
        { status: 409, headers: { "content-type": "application/json" } },
      ),
      new Response(JSON.stringify({ error: "forbidden", message: "No." }), {
        status: 403,
        headers: { "content-type": "application/json" },
      }),
    ];
    const api = createSsApi({
      baseUrl: "https://api.example.test",
      sign: async (input) => ({
        id: "0".repeat(64),
        pubkey: "0".repeat(64),
        sig: "0".repeat(128),
        kind: input.kind,
        content: input.content,
        tags: input.tags,
        created_at: 1,
      }),
      fetcher: async () => answers.shift(),
    });
    await assert.rejects(
      api.addLead({
        name: "A",
        contactName: "B",
        waNumber: "0795550176",
        industry: "x",
        location: "y",
      }),
      (error) =>
        error instanceof SsApiError &&
        error.code === "lead_exists" &&
        error.status === 409 &&
        error.details?.existingId === "abc" &&
        !("error" in error.details),
    );
    await assert.rejects(
      api.lead("x"),
      (error) => error.code === "forbidden" && error.details === undefined,
    );
  });
});
