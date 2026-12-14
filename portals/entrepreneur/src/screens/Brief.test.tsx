// entrepreneur/Brief behaviour: what the page says from its view model, that the brief itself holds no number, the dial tap
// (one post, the first callStartedAt kept) and the links. The pixels and the exact copy are checked by
// `pnpm -C portals/entrepreneur test:screens` (visual entry entrepreneur/Brief); this file checks what a picture cannot.
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { domPage, fixture, testing } from "../../tests/unit/callDom.ts";
import {
  type BriefVm,
  type DialAnswer,
  DIAL_REUSE_MS,
  briefPoints,
  createDialControl,
  languageWord,
} from "./Brief.vm.ts";

const board = fixture<BriefVm>("Brief");
const vmWith = (patch: Partial<BriefVm>): BriefVm => ({ ...board, ...patch });
/** The brief as the server sends it: no number. */
const brief = vmWith({ phone: null });

const page = domPage();
before(() => page.install());
afterEach(() => page.cleanup());
after(() => page.close());

type Props = {
  onNavigate?: (href: string, event: { preventDefault(): void }) => void;
  onHelp?: () => void;
  onCall?: () => void;
  calling?: boolean;
  callFailed?: boolean;
  onPreview?: () => void;
};

async function draw(vm: BriefVm, props: Props = {}) {
  const lib = await testing();
  const { BriefScreen } = await import("./Brief.tsx");
  const view = lib.render(lib.createElement(BriefScreen, { vm, ...props }));
  const show = (next: BriefVm, nextProps: Props = props) =>
    view.rerender(lib.createElement(BriefScreen, { vm: next, ...nextProps }));
  return {
    ...view,
    show,
    fireEvent: lib.fireEvent,
    body: lib.within(document.body),
  };
}

test("the tag, the business, the try, the three numbered points and what she earns", async () => {
  const { body } = await draw(brief);
  assert.ok(body.getByText("Preview not opened, 3 days"));
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Corner Bakery",
  );
  assert.ok(body.getByText("Bakery, Tembisa. Try 1 of 3."));
  const points = body.getAllByRole("listitem").map((li) => li.textContent);
  assert.deepEqual(points, [
    "1Her preview is ready and she has not seen it.",
    "2It shows her cakes, prices and her Tembisa address.",
    "3Ask her to open the link while you talk.",
  ]);
  assert.ok(body.getByText("If she pays, you earn"));
  assert.ok(body.getByText("R50 a month"));
});

test("the owner's facts come from the view model, dates as 4 December, and a row without data is left out", async () => {
  const { body, show } = await draw(brief);
  assert.ok(body.getByText("Ma Dlamini"));
  assert.ok(body.getByText("English"));
  assert.ok(body.getByText("4 December"));
  assert.ok(body.getByText("5 December"));
  assert.ok(body.getByText("After 14:00"));
  show(vmWith({ phone: null, previewSentAt: null, bestTime: null }));
  assert.equal(body.queryByText("Preview sent"), null);
  assert.equal(body.queryByText("Best time"), null);
  assert.ok(body.getByText("Said yes to a preview"));
});

test("with no say[] it shows the standard three points from the guide, never an empty box", async () => {
  const { body, show } = await draw(vmWith({ phone: null, say: [] }));
  assert.deepEqual(
    body.getAllByRole("listitem").map((li) => li.textContent),
    [
      "1Say who you are and that you call from Signal Story.",
      "2Say her website preview is ready for her to see.",
      "3Ask her to open the link while you talk.",
    ],
  );
  // Blank lines are no points, and only three are ever shown.
  show(
    vmWith({ phone: null, say: ["", "  "], standardSay: ["a", "b", "c", "d"] }),
  );
  assert.deepEqual(
    body.getAllByRole("listitem").map((li) => li.textContent),
    ["1a", "2b", "3c"],
  );
  // Nothing at all to say: the heading goes too, so there is no empty box.
  show(vmWith({ phone: null, say: [], standardSay: [] }));
  assert.equal(body.queryAllByRole("listitem").length, 0);
  assert.equal(body.queryByText("What to say"), null);
});

test("briefPoints: the owner's own three win, trimmed and capped at three", () => {
  assert.deepEqual(
    briefPoints({ say: [" one ", "two", "three", "four"], standardSay: ["x"] }),
    ["one", "two", "three"],
  );
  assert.deepEqual(briefPoints({ say: [], standardSay: ["x", "y", "z"] }), [
    "x",
    "y",
    "z",
  ]);
});

test("the brief holds no number: the call button reads Call, and no run of 7 digits is on the page", async () => {
  const { body, container } = await draw(brief);
  assert.ok(body.getByRole("button", { name: "Call" }));
  assert.equal(
    /\d[\d\s]{6,}\d/.test(container.textContent ?? ""),
    false,
    "no phone number in the page text",
  );
  assert.equal(JSON.stringify(brief).includes("tel:"), false);
});

test("after the dial answer the number is on the call button only", async () => {
  const { body, container, show } = await draw(brief);
  assert.equal((container.textContent ?? "").includes("082 555 0171"), false);
  show(vmWith({ phone: "082 555 0171" }));
  assert.ok(body.getByRole("button", { name: "Call 082 555 0171" }));
  const mentions =
    (container.textContent ?? "").split("082 555 0171").length - 1;
  assert.equal(mentions, 1, "the number appears once, on the call button");
});

test("a tap on Call reports to onCall once per tap, and while calling the button ignores taps", async () => {
  const taps: string[] = [];
  const { body, fireEvent, show } = await draw(brief, {
    onCall: () => taps.push("call"),
  });
  fireEvent.click(body.getByRole("button", { name: "Call" }));
  assert.deepEqual(taps, ["call"]);
  show(brief, { onCall: () => taps.push("call"), calling: true });
  const busy = body.getByRole("button", { name: "Call" });
  assert.equal(busy.getAttribute("aria-busy"), "true");
  fireEvent.click(busy);
  assert.deepEqual(taps, ["call"], "a tap while the dial is out does nothing");
});

test("a failed dial says so above the buttons and the button is still there to tap again", async () => {
  const { body, show } = await draw(brief);
  assert.equal(body.queryByText(/could not get her number/), null);
  show(brief, { callFailed: true });
  assert.ok(body.getByText(/could not get her number/));
  assert.ok(body.getByRole("button", { name: "Call" }));
});

test("every link to another page calls onNavigate with its address, and follows a new view model", async () => {
  const seen: string[] = [];
  const onNavigate = (href: string, event: { preventDefault(): void }) => {
    seen.push(href);
    event.preventDefault();
  };
  const { body, fireEvent, show } = await draw(brief, { onNavigate });
  fireEvent.click(body.getByRole("link", { name: "Back" }));
  fireEvent.click(body.getByRole("link", { name: "Message her" }));
  fireEvent.click(
    body.getByRole("link", {
      name: "What happened so far, and what to say back",
    }),
  );
  fireEvent.click(body.getByRole("link", { name: "My account" }));
  assert.deepEqual(seen, [
    "/calls",
    "/chat/b-17",
    "/calls/c-41/history",
    "/me",
  ]);
  show(vmWith({ phone: null, chatHref: "/chat/b-99" }), { onNavigate });
  assert.equal(
    body.getByRole("link", { name: "Message her" }).getAttribute("href"),
    "/chat/b-99",
  );
});

test("the help icon calls onHelp, and See her preview only exists with a preview", async () => {
  let helped = 0;
  let previewed = 0;
  const { body, fireEvent, show } = await draw(brief, {
    onHelp: () => helped++,
    onPreview: () => previewed++,
  });
  fireEvent.click(body.getByRole("link", { name: "Help with this screen" }));
  assert.equal(helped, 1);
  fireEvent.click(body.getByRole("button", { name: "See her preview" }));
  assert.equal(previewed, 1);
  show(vmWith({ phone: null, previewHref: null }));
  assert.equal(body.queryByRole("button", { name: "See her preview" }), null);
});

// The dial tap itself: the control the wiring puts behind the call button.
function dialRig(answers: DialAnswer[]) {
  const log: string[] = [];
  let clock = 1_000_000;
  let next = 0;
  const posts: string[] = [];
  const control = createDialControl({
    post: async (callId) => {
      posts.push(callId);
      const answer = answers[Math.min(next, answers.length - 1)];
      next += 1;
      if (answer === undefined) throw new Error("no answer");
      return answer;
    },
    open: (tel) => log.push(tel),
    now: () => clock,
  });
  return { control, log, posts, advance: (ms: number) => (clock += ms) };
}

const FIRST: DialAnswer = {
  tel: "tel:+27825550171",
  callStartedAt: "2026-12-08T10:00:00+02:00",
};
const LATER: DialAnswer = {
  tel: "tel:+27825550171",
  callStartedAt: "2026-12-08T10:12:00+02:00",
};

test("dial: the tap posts /dial once and opens tel:", async () => {
  const { control, log, posts } = dialRig([FIRST]);
  await control.tap("c-41");
  assert.deepEqual(posts, ["c-41"]);
  assert.deepEqual(log, ["tel:+27825550171"]);
  assert.equal(control.callStartedAt("c-41"), FIRST.callStartedAt);
});

test("dial: a second tap within 10 minutes does not post and does not move callStartedAt", async () => {
  const { control, log, posts, advance } = dialRig([FIRST, LATER]);
  await control.tap("c-41");
  advance(DIAL_REUSE_MS - 1);
  await control.tap("c-41");
  assert.equal(posts.length, 1, "one post");
  assert.equal(log.length, 2, "the number is opened again");
  assert.equal(control.callStartedAt("c-41"), FIRST.callStartedAt);
});

test("dial: after 10 minutes a tap posts again but callStartedAt stays the first one", async () => {
  const { control, posts, advance } = dialRig([FIRST, LATER]);
  await control.tap("c-41");
  advance(DIAL_REUSE_MS);
  await control.tap("c-41");
  assert.equal(posts.length, 2);
  assert.equal(
    control.callStartedAt("c-41"),
    FIRST.callStartedAt,
    "the server's later answer never moves it",
  );
});

test("dial: two taps while the post is out make one post", async () => {
  const { control, log, posts } = dialRig([FIRST]);
  await Promise.all([control.tap("c-41"), control.tap("c-41")]);
  assert.equal(posts.length, 1);
  assert.equal(log.length, 1);
});

test("dial: a failed post opens nothing, remembers nothing and the next tap tries again", async () => {
  const { control, log, posts } = dialRig([]);
  await assert.rejects(control.tap("c-41"));
  assert.equal(log.length, 0);
  assert.equal(control.callStartedAt("c-41"), null);
  await assert.rejects(control.tap("c-41"));
  assert.equal(posts.length, 2);
});

test("dial: each call has its own number and start time", async () => {
  const { control, posts } = dialRig([FIRST, LATER]);
  await control.tap("c-41");
  await control.tap("c-42");
  assert.deepEqual(posts, ["c-41", "c-42"]);
  assert.equal(control.callStartedAt("c-42"), LATER.callStartedAt);
});

test("the language is written as a word for en and fr, and a code the portal does not know shows as sent", async () => {
  assert.deepEqual(
    ["en", "fr", "zu"].map((code) =>
      languageWord(code, { en: "English", fr: "French" }),
    ),
    ["English", "French", "zu"],
  );
  const lib = await testing();
  const { BriefScreen } = await import("./Brief.tsx");
  lib.render(
    lib.createElement(BriefScreen, { vm: vmWith({ language: "fr" }) }),
  );
  assert.ok(lib.within(document.body).getByText("French"));
});
