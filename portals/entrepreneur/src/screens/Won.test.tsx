// entrepreneur/Won behaviour: the figures come from the view model as rand, the month is named in Johannesburg, and both
// links report their click. The pixels and the exact copy are checked by `pnpm -C portals/entrepreneur test:screens`
// (visual entry entrepreneur/Won).
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { domPage, fixture, testing } from "../../tests/unit/callDom.ts";
import type { WonVm } from "./Won.vm.ts";

const board = fixture<WonVm>("Won");

const page = domPage();
before(() => page.install());
afterEach(() => page.cleanup());
after(() => page.close());

async function draw(
  vm: WonVm,
  onNavigate?: (href: string, event: { preventDefault(): void }) => void,
) {
  const lib = await testing();
  const { WonScreen } = await import("./Won.tsx");
  const view = lib.render(lib.createElement(WonScreen, { vm, onNavigate }));
  return { ...view, fireEvent: lib.fireEvent, body: lib.within(document.body) };
}

test("the board: who paid, what it adds a month and where December stands", async () => {
  const { body } = await draw(board);
  assert.ok(body.getByText("Corner Bakery paid"));
  assert.ok(body.getByText("+R50 a month"));
  assert.ok(
    body.getByText("For as long as she stays. You are on R1,050 for December."),
  );
});

test("money is whole cents shown as rand, and the month follows the Johannesburg clock", async () => {
  // 22:30 UTC on 30 November is already 1 December in Johannesburg.
  const { body } = await draw({
    ...board,
    earnCents: 2667,
    monthSoFarCents: 2667,
    now: "2026-11-30T22:30:00Z",
  });
  assert.ok(body.getByText("+R26.67 a month"));
  assert.ok(body.getByText(/You are on R26\.67 for December\./));
});

test("See my earnings and Back to my calls are links that report their click", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await draw(board, (href, event) => {
    seen.push(href);
    event.preventDefault();
  });
  const earnings = body.getByRole("link", { name: "See my earnings" });
  const back = body.getByRole("link", { name: "Back to my calls" });
  assert.equal(earnings.getAttribute("href"), "/earnings");
  assert.equal(back.getAttribute("href"), "/calls");
  fireEvent.click(earnings);
  fireEvent.click(back);
  assert.deepEqual(seen, ["/earnings", "/calls"]);
});
