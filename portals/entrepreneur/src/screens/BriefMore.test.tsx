// entrepreneur/BriefMore behaviour: the dated history, the "Today" line with the try, the three answers, the links. The
// pixels and the exact copy are checked by `pnpm -C portals/entrepreneur test:screens` (entrepreneur/BriefMore).
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { domPage, fixture, testing } from "../../tests/unit/callDom.ts";
import { type BriefMoreVm, sayBack } from "./BriefMore.vm.ts";

const board = fixture<BriefMoreVm>("BriefMore");
const vmWith = (patch: Partial<BriefMoreVm>): BriefMoreVm => ({
  ...board,
  ...patch,
});

const page = domPage();
before(() => page.install());
afterEach(() => page.cleanup());
after(() => page.close());

type Props = {
  onNavigate?: (href: string, event: { preventDefault(): void }) => void;
  onHelp?: () => void;
};

async function draw(vm: BriefMoreVm, props: Props = {}) {
  const lib = await testing();
  const { BriefMoreScreen } = await import("./BriefMore.tsx");
  const view = lib.render(lib.createElement(BriefMoreScreen, { vm, ...props }));
  const show = (next: BriefMoreVm, nextProps: Props = props) =>
    view.rerender(
      lib.createElement(BriefMoreScreen, { vm: next, ...nextProps }),
    );
  return {
    ...view,
    show,
    fireEvent: lib.fireEvent,
    body: lib.within(document.body),
  };
}

test("the title names the business and the history is dated in order, then Today with the try", async () => {
  const { body } = await draw(board);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Corner Bakery so far",
  );
  const rows = [
    ...document.querySelectorAll("main > div:nth-of-type(1) > *"),
  ].map((row) => row.textContent);
  assert.deepEqual(rows, [
    "30 NovOffer sent on WhatsApp.",
    "4 DecShe replied: Build it.",
    "5 DecPreview sent. She has not opened it.",
    "7 DecReminder sent. Not opened.",
    "TodayYours. Try 1 of 3.",
  ]);
});

test("the try on the Today line follows the view model, and a day is read in Johannesburg", async () => {
  const { body, show } = await draw(board);
  show(
    vmWith({
      triesUsed: 3,
      // 23:30 in UTC on 3 December is 01:30 on 4 December in Johannesburg.
      timeline: [{ id: "x", at: "2026-12-03T23:30:00Z", text: "Late." }],
    }),
  );
  assert.ok(body.getByText("Yours. Try 3 of 3."));
  assert.ok(body.getByText("4 Dec"));
  assert.equal(body.queryByText("3 Dec"), null);
});

test("the three answers carry the owner's words in quotes", async () => {
  const { body } = await draw(board);
  assert.ok(body.getByText("“R500 is too much”"));
  assert.ok(
    body.getByText(
      "Good. The posts go there. The website is what shows on Google.",
    ),
  );
  assert.ok(body.getByText("If she says"));
});

test("no answers: the heading goes too, so there is no empty box; blank ones are dropped and only three show", async () => {
  const { body, show } = await draw(vmWith({ ifSheSays: [] }));
  assert.equal(body.queryByText("If she says"), null);
  const four = [1, 2, 3, 4].map((n) => ({
    id: `a${n}`,
    quote: `q${n}`,
    answer: `r${n}`,
  }));
  assert.equal(sayBack({ ifSheSays: four }).length, 3);
  assert.equal(
    sayBack({ ifSheSays: [{ id: "b", quote: " ", answer: "x" }] }).length,
    0,
  );
  show(vmWith({ ifSheSays: four }));
  assert.equal(body.queryByText("“q4”"), null);
  assert.ok(body.getByText("“q3”"));
});

test("the back arrow, alerts and account call onNavigate with their address; help calls onHelp", async () => {
  const seen: string[] = [];
  let helped = 0;
  const { body, fireEvent } = await draw(board, {
    onNavigate: (href, event) => {
      seen.push(href);
      event.preventDefault();
    },
    onHelp: () => helped++,
  });
  fireEvent.click(body.getByRole("link", { name: "Back" }));
  fireEvent.click(body.getByRole("link", { name: /^Alerts/ }));
  fireEvent.click(body.getByRole("link", { name: "My account" }));
  fireEvent.click(body.getByRole("link", { name: "Help with this screen" }));
  assert.deepEqual(seen, ["/calls/c-41", "/alerts", "/me"]);
  assert.equal(helped, 1);
});
