// P2-T40: the Pipeline page wired to the relay. Rendered in jsdom with a fake of the typed client: what is checked is the
// wiring (which request a move makes, what the board shows from each answer, when it reads again). The relay's own rules are
// checked by its tests; the real app by tests/e2e/ss-pipeline.spec.ts.
import assert from "node:assert/strict";
import { after, afterEach, before, describe, mock, test } from "node:test";
import { JSDOM } from "jsdom";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

let React;
let rtl;
let PipelineRoute;
let SsApiError;
let toVm;
let hook;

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
  ({ PipelineRoute } = await import("./PipelineRoute.tsx"));
  toVm = await import("./toVm.ts");
  hook = await import("./usePipeline.ts");
  ({ SsApiError } = await import("../api/client.ts"));
});

afterEach(() => {
  rtl.cleanup();
  mock.timers.reset();
});
after(() => dom.window.close());

const h = (...args) => React.createElement(...args);
const NOW = new Date("2026-12-11T09:00:00Z");

const card = (id, name, change = {}) => ({
  id,
  name,
  industryId: "upholstery",
  location: "Soweto",
  stageChangedAt: "2026-12-10T08:00:00Z",
  lastActivityAt: "2026-12-10T08:00:00Z",
  entrepreneurId: null,
  stuck: false,
  ...change,
});

const column = (stage, count, cards, change = {}) => ({
  stage,
  count,
  moveOnPercent: null,
  stuck: null,
  more: count > cards.length,
  cards,
  ...change,
});

/** The board with `offer` in Offer sent and `lost` in Lost, and the counts the relay would give. */
function board({ offer = ["b1", "b2"], lost = ["g1"], said = [] } = {}) {
  const names = {
    b1: "Dube Funeral Home",
    b2: "TL Reupholstery",
    g1: "Ace Tyres",
  };
  const cards = (ids) => ids.map((id) => card(id, names[id] ?? id));
  return {
    period: "30d",
    inPipeline: 53,
    monthlyValueCents: 2_650_000,
    columns: [
      column("not_contacted", 1020, cards([]), { moveOnPercent: 100 }),
      column("offer_sent", 844 + offer.length, cards(offer), {
        moveOnPercent: 15,
        stuck: 14,
      }),
      column("said_build_it", 2 + said.length, cards(said)),
      column("preview_sent", 12, cards([])),
      column("opened_not_paying", 39, cards([])),
      column("paying", 42, cards([])),
      column("lost", 147 + lost.length, cards(lost)),
    ],
    whereTheyStop: [{ reason: "offerNotAnswered", percent: 85 }],
    stuck: [{ kind: "offerIgnored", count: 14 }],
    totals: { found: 412, offersSent: 380, saidBuildIt: 22 },
    byCampaign: [
      {
        id: "camp-1",
        name: "Upholstery",
        place: "Soweto and Tembisa",
        found: 412,
        offersSent: 380,
        saidBuildIt: 22,
        buildItPercent: 5.8,
        previews: null,
        paying: null,
        offerToPayingPercent: null,
        costPerClient: null,
      },
    ],
    keeping: null,
  };
}

/** A fake of the pipeline half of the typed client: it answers the boards given, in order, and keeps every call. */
function fakeApi(boards, overrides = {}) {
  const calls = [];
  let reads = 0;
  return {
    calls,
    async pipeline() {
      calls.push(["pipeline"]);
      const answer = boards[Math.min(reads, boards.length - 1)];
      reads += 1;
      if (answer instanceof Error) throw answer;
      return structuredClone(answer);
    },
    async moveCard(body) {
      calls.push(["moveCard", body]);
      return {};
    },
    ...overrides,
  };
}

const settled = () => rtl.act(async () => {});
const columnEl = (name) =>
  rtl.screen.getByText(name, { selector: "h3" }).closest("section");
const cardIn = (name, card) =>
  rtl.within(columnEl(name)).getByText(card).closest("[draggable='true']");
const dataTransfer = () => {
  const store = new Map();
  return {
    effectAllowed: "all",
    dropEffect: "move",
    setData: (type, value) => store.set(type, value),
    getData: (type) => store.get(type) ?? "",
  };
};
function drag(fromColumn, name, toColumn) {
  const transfer = dataTransfer();
  rtl.fireEvent.dragStart(cardIn(fromColumn, name), { dataTransfer: transfer });
  rtl.fireEvent.dragOver(columnEl(toColumn), { dataTransfer: transfer });
  rtl.fireEvent.drop(columnEl(toColumn), { dataTransfer: transfer });
}

async function mount(api, extra = {}) {
  const opened = [];
  const view = rtl.render(
    h(PipelineRoute, {
      api,
      onOpen: (path) => opened.push(path),
      now: () => NOW,
      industry: (id) => (id === "upholstery" ? "Upholstery" : undefined),
      ...extra,
    }),
  );
  await rtl.waitFor(() =>
    assert.ok(rtl.screen.getByText("Offer sent", { selector: "h3" })),
  );
  return { ...view, opened };
}

describe("Pipeline wired", () => {
  test("the board shows the relay's columns, counts, header line and the campaigns it counts", async () => {
    await mount(fakeApi([board()]));
    assert.ok(
      rtl.screen.getByText("53 in the pipeline, worth R26,500 a month"),
    );
    assert.ok(rtl.within(columnEl("Offer sent")).getByText("846"));
    assert.ok(rtl.within(columnEl("Offer sent")).getByText("TL Reupholstery"));
    assert.ok(
      rtl.within(columnEl("Offer sent")).getAllByText("Upholstery, Soweto"),
    );
    assert.ok(rtl.within(columnEl("Lost")).getByText("148"));
    assert.ok(rtl.within(columnEl("Offer sent")).getAllByText("Moved yesterday"));
    // The campaign's previews and paying are not counted yet: drawn empty, never as a zero.
    assert.ok(rtl.screen.getByText("Soweto and Tembisa"));
  });

  test("states: loading, a refused role and a failed read each say so, and Try again reads again", async () => {
    const refused = fakeApi([new SsApiError("forbidden", { status: 403 })]);
    const first = rtl.render(h(PipelineRoute, { api: refused, onOpen() {} }));
    await rtl.waitFor(() =>
      assert.ok(rtl.screen.getByText("Your role cannot see the pipeline.")),
    );
    first.unmount();
    const down = fakeApi([
      new SsApiError("unavailable", { status: 503 }),
      board(),
    ]);
    rtl.render(h(PipelineRoute, { api: down, onOpen() {}, now: () => NOW }));
    await rtl.waitFor(() =>
      assert.ok(rtl.screen.getByText("The pipeline could not be loaded.")),
    );
    rtl.fireEvent.click(rtl.screen.getByText("Try again"));
    await rtl.waitFor(() =>
      assert.ok(rtl.screen.getByText("Offer sent", { selector: "h3" })),
    );
  });

  test("drag_offer_sent_to_lost: the card is sent to the relay from the stage the admin saw, and the counts change by one each", async () => {
    const api = fakeApi([
      board(),
      board({ offer: ["b1"], lost: ["g1", "b2"] }),
    ]);
    await mount(api);
    assert.ok(rtl.within(columnEl("Offer sent")).getByText("846"));
    assert.ok(rtl.within(columnEl("Lost")).getByText("148"));
    drag("Offer sent", "TL Reupholstery", "Lost");
    await rtl.waitFor(() =>
      assert.equal(api.calls.filter((c) => c[0] === "pipeline").length, 2),
    );
    assert.deepEqual(api.calls.find((c) => c[0] === "moveCard")[1], {
      businessId: "b2",
      to: "lost",
      expectedFrom: "offer_sent",
    });
    // The counts come from the relay's second answer: one fewer, one more.
    await rtl.waitFor(() => {
      assert.ok(rtl.within(columnEl("Offer sent")).getByText("845"));
      assert.ok(rtl.within(columnEl("Lost")).getByText("149"));
    });
    assert.ok(rtl.within(columnEl("Lost")).getByText("TL Reupholstery"));
    assert.ok(
      !rtl.within(columnEl("Offer sent")).queryByText("TL Reupholstery"),
    );
  });

  test("drag_offer_sent_to_lost: a card moved twice before the first answer is sent from where the first put it", async () => {
    const api = fakeApi([board()]);
    await mount(api);
    drag("Offer sent", "TL Reupholstery", "Said Build it");
    drag("Said Build it", "TL Reupholstery", "Lost");
    await settled();
    const moves = api.calls.filter((c) => c[0] === "moveCard").map((c) => c[1]);
    assert.deepEqual(
      moves.map((m) => [m.to, m.expectedFrom]),
      [
        ["said_build_it", "offer_sent"],
        ["lost", "said_build_it"],
      ],
    );
  });

  test("drop_on_paying_is_refused: the card goes back and the notice carries the relay's own reason, not the page's copy", async () => {
    const api = fakeApi([board()], {
      async moveCard(body) {
        api.calls.push(["moveCard", body]);
        // Deliberately NOT the local pipeline-wire wording: the notice must show the relay's sentence.
        throw new SsApiError("paying_needs_payment", {
          status: 409,
          message: "The relay says paying waits for payment.",
        });
      },
    });
    await mount(api);
    drag("Offer sent", "TL Reupholstery", "Paying");
    await rtl.waitFor(() => assert.ok(rtl.screen.getByRole("alert")));
    const notice = rtl.screen.getByRole("alert").textContent;
    assert.match(
      notice,
      /Could not move TL Reupholstery\. It is back in Offer sent\./,
    );
    assert.match(notice, /The relay says paying waits for payment\./);
    assert.ok(
      !notice.includes("A card moves to Paying when the payment arrives."),
      "the local copy is not shown over the relay's words",
    );
    assert.ok(rtl.within(columnEl("Offer sent")).getByText("TL Reupholstery"));
    assert.ok(!rtl.within(columnEl("Paying")).queryByText("TL Reupholstery"));
    assert.ok(rtl.within(columnEl("Offer sent")).getByText("846"));
    // A refusal is the relay's answer: no read of the board follows.
    assert.equal(api.calls.filter((c) => c[0] === "pipeline").length, 1);
  });

  test("a board read landing while a move is in flight does not forget where the first move put the card", async () => {
    let releaseFirst;
    let moves = 0;
    const api = fakeApi([board()], {
      async moveCard(body) {
        api.calls.push(["moveCard", body]);
        moves += 1;
        if (moves === 1) {
          await new Promise((resolve) => {
            releaseFirst = resolve;
          });
        }
        return {};
      },
    });
    await mount(api);
    drag("Offer sent", "TL Reupholstery", "Said Build it");
    // A focus read lands while the first move is still unanswered, and it returns the same board.
    window.dispatchEvent(new window.Event("focus"));
    await settled();
    assert.equal(api.calls.filter((c) => c[0] === "pipeline").length, 2);
    drag("Said Build it", "TL Reupholstery", "Lost");
    await settled();
    const sent = api.calls.filter((c) => c[0] === "moveCard").map((c) => c[1]);
    assert.deepEqual(
      sent.map((m) => [m.to, m.expectedFrom]),
      [
        ["said_build_it", "offer_sent"],
        ["lost", "said_build_it"],
      ],
      "the second move is sent from where the in-flight first move put the card",
    );
    releaseFirst();
    await settled();
  });

  test("drop_on_paying_is_refused: a reason the page has no words for leaves the board's own line alone", async () => {
    const api = fakeApi([board()], {
      async moveCard() {
        throw new SsApiError("unavailable", { status: 503 });
      },
    });
    await mount(api);
    drag("Offer sent", "TL Reupholstery", "Lost");
    await rtl.waitFor(() => assert.ok(rtl.screen.getByRole("alert")));
    assert.match(
      rtl.screen.getByRole("alert").textContent.trim(),
      /^Problem:Could not move TL Reupholstery\. It is back in Offer sent\.$/,
    );
  });

  test("stale_card: a card someone else moved first is read again and shown in its new column", async () => {
    const api = fakeApi([board(), board({ offer: ["b1"], said: ["b2"] })], {
      async moveCard(body) {
        api.calls.push(["moveCard", body]);
        throw new SsApiError("stage_changed", {
          status: 409,
          message: "Someone moved this card. Look at it again.",
          details: { currentStage: "said_build_it" },
        });
      },
    });
    await mount(api);
    drag("Offer sent", "TL Reupholstery", "Lost");
    await rtl.waitFor(() =>
      assert.ok(
        rtl.within(columnEl("Said Build it")).getByText("TL Reupholstery"),
      ),
    );
    assert.ok(!rtl.within(columnEl("Lost")).queryByText("TL Reupholstery"));
    assert.ok(
      !rtl.within(columnEl("Offer sent")).queryByText("TL Reupholstery"),
    );
    assert.equal(api.calls.filter((c) => c[0] === "pipeline").length, 2);
  });

  test("refresh: the board is read again every 30 seconds, and not before", async () => {
    mock.timers.enable({ apis: ["setInterval"] });
    const api = fakeApi([board()]);
    rtl.render(h(PipelineRoute, { api, onOpen() {}, now: () => NOW }));
    await settled();
    const reads = () => api.calls.filter((c) => c[0] === "pipeline").length;
    assert.equal(hook.PIPELINE_REFRESH_MS, 30_000);
    assert.equal(reads(), 1);
    mock.timers.tick(29_999);
    await settled();
    assert.equal(reads(), 1);
    mock.timers.tick(1);
    await settled();
    assert.equal(reads(), 2);
    mock.timers.tick(30_000);
    await settled();
    assert.equal(reads(), 3);
  });

  test("refresh: a window that gets focus reads the board again, and a closed page reads no more", async () => {
    mock.timers.enable({ apis: ["setInterval"] });
    const api = fakeApi([board()]);
    const view = rtl.render(
      h(PipelineRoute, { api, onOpen() {}, now: () => NOW }),
    );
    await settled();
    const reads = () => api.calls.filter((c) => c[0] === "pipeline").length;
    window.dispatchEvent(new window.Event("focus"));
    await settled();
    assert.equal(reads(), 2);
    view.unmount();
    window.dispatchEvent(new window.Event("focus"));
    mock.timers.tick(60_000);
    await settled();
    assert.equal(reads(), 2);
  });

  test("refresh: a board that says nothing new keeps the page as it is, a changed one replaces it, a failed read keeps it", async () => {
    mock.timers.enable({ apis: ["setInterval"] });
    const changed = board();
    changed.columns[1].cards[0].name = "Dube Funeral Services";
    const api = fakeApi([
      board(),
      board(),
      new SsApiError("unavailable", { status: 503 }),
      changed,
    ]);
    rtl.render(h(PipelineRoute, { api, onOpen() {}, now: () => NOW }));
    await settled();
    const node = cardIn("Offer sent", "TL Reupholstery");
    mock.timers.tick(30_000);
    await settled();
    assert.equal(
      cardIn("Offer sent", "TL Reupholstery"),
      node,
      "the same board does not rebuild the page",
    );
    mock.timers.tick(30_000);
    await settled();
    assert.ok(rtl.within(columnEl("Offer sent")).getByText("TL Reupholstery"));
    mock.timers.tick(30_000);
    await settled();
    assert.ok(
      rtl.within(columnEl("Offer sent")).getByText("Dube Funeral Services"),
    );
  });

  test("a card opens its lead", async () => {
    const { opened } = await mount(fakeApi([board()]));
    rtl.fireEvent.click(
      rtl.within(columnEl("Offer sent")).getByText("TL Reupholstery"),
    );
    assert.deepEqual(opened, ["/discovery/leads/b2"]);
  });
});

describe("toVm", () => {
  test("ageWords counts Johannesburg days", () => {
    // 23:30 UTC on the 10th is 01:30 on the 11th in Johannesburg: the same day as 09:00 UTC on the 11th.
    assert.equal(toVm.ageWords("2026-12-10T23:30:00Z", NOW), "today");
    assert.equal(toVm.ageWords("2026-12-10T08:00:00Z", NOW), "yesterday");
    assert.equal(toVm.ageWords("2026-12-07T08:00:00Z", NOW), "4 days ago");
  });

  test("refusalWords has words for the relay's four refusals and none for the rest", () => {
    for (const code of [
      "paying_needs_payment",
      "paying_is_owned_by_billing",
      "same_stage",
      "stage_changed",
    ])
      assert.ok(toVm.refusalWords(code), code);
    assert.equal(toVm.refusalWords("unavailable"), undefined);
  });

  test("a column holds the relay's count, the cards not shown, and a stuck line only when something is stuck", () => {
    const vm = toVm.pipelineVm(board(), NOW, () => undefined);
    const offer = vm.columns.find((c) => c.stage === "offer_sent");
    assert.equal(offer.count, 846);
    assert.equal(offer.hidden, 844);
    assert.equal(offer.stuck, 14);
    assert.equal(offer.movePercent, 15);
    const said = vm.columns.find((c) => c.stage === "said_build_it");
    assert.equal(said.stuck, undefined);
    assert.equal(said.movePercent, undefined);
    assert.equal(vm.monthlyValue, 26_500);
    assert.deepEqual(
      vm.columns.map((c) => c.stage),
      [
        "not_contacted",
        "offer_sent",
        "said_build_it",
        "preview_sent",
        "opened_not_paying",
        "paying",
        "lost",
      ],
    );
  });
});
