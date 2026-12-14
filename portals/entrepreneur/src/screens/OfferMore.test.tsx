// entrepreneur/OfferMore: one add-on is picked at a time, the money below follows the pick, the button sends the pick on
// screen, and a new view model is never ignored: a pick that is no longer in the list falls back to the server's own.
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, installDom, recorder } from "../../tests/unit/dom.ts";
import { OfferMoreScreen, addonName, periodText } from "./OfferMore.tsx";
import type { OfferMoreSend, OfferMoreVm } from "./OfferMore.vm.ts";

installDom();
const vm = fixture<OfferMoreVm>("OfferMore");
const send = "Send it to her in the chat";

test("the server's selected add-on is picked at first and its money shows", async () => {
  const { body } = await draw(OfferMoreScreen, { vm });
  // A ChoiceCard is one toggle button: aria-pressed is the picked state.
  const cards = body
    .getAllByRole("button")
    .filter((b) => b.getAttribute("aria-pressed") !== null);
  assert.equal(cards.length, 3);
  assert.equal(
    body
      .getByRole("button", { name: /We post for you/ })
      .getAttribute("aria-pressed"),
    "true",
  );
  assert.equal(
    body
      .getByRole("button", { name: /Google care/ })
      .getAttribute("aria-pressed"),
    "false",
  );
  // The server's figures, rendered as written: R150, R90 and R150 more; R300 today, then R500 a month.
  assert.equal(body.getAllByText("You earn R150 a month more").length, 2);
  assert.ok(body.getByText("You earn R90 a month more"));
  assert.ok(body.getByText("R300 for 8 to 25 December"));
  assert.ok(body.getByText("R500 a month"));
});

test("picking another add-on changes the money and what the button sends", async () => {
  const sent: OfferMoreSend[] = [];
  const { body, fireEvent } = await draw(OfferMoreScreen, {
    vm,
    onSend: (b) => sent.push(b),
  });
  fireEvent.click(body.getByRole("button", { name: /Google care/ }));
  assert.equal(
    body
      .getByRole("button", { name: /Google care/ })
      .getAttribute("aria-pressed"),
    "true",
  );
  assert.ok(body.getByText("R180 for 8 to 25 December"));
  assert.equal(body.queryByText("R300 for 8 to 25 December"), null);
  fireEvent.click(body.getByRole("button", { name: send }));
  assert.deepEqual(sent, [{ kind: "offer_more", addon: "google_care" }]);
});

test("a pick that the new view model no longer lists falls back, and never sends the old id", async () => {
  const sent: OfferMoreSend[] = [];
  const onSend = (b: OfferMoreSend) => sent.push(b);
  const { body, fireEvent, show } = await draw(OfferMoreScreen, { vm, onSend });
  fireEvent.click(body.getByRole("button", { name: /Google care/ }));
  show({
    vm: {
      ...vm,
      addons: vm.addons.filter((a) => a.code !== "google_care"),
      selected: "whatsapp_assistant",
    },
    onSend,
  });
  assert.equal(body.queryByRole("button", { name: /Google care/ }), null);
  assert.equal(
    body
      .getByRole("button", { name: /WhatsApp assistant/ })
      .getAttribute("aria-pressed"),
    "true",
  );
  fireEvent.click(body.getByRole("button", { name: send }));
  assert.deepEqual(sent, [{ kind: "offer_more", addon: "whatsapp_assistant" }]);
});

test("with nothing to offer the button is disabled and sends nothing", async () => {
  const sent: OfferMoreSend[] = [];
  const { body, fireEvent } = await draw(OfferMoreScreen, {
    vm: { ...vm, addons: [] },
    onSend: (b) => sent.push(b),
  });
  // The library button stays focusable and announces aria-disabled; it never calls onSend.
  const button = body.getByRole("button", { name: send });
  assert.equal(button.getAttribute("aria-disabled"), "true");
  fireEvent.click(button);
  assert.deepEqual(sent, []);
});

test("the back arrow goes to the client page", async () => {
  const { paths, onNavigate } = recorder();
  const { fireEvent } = await draw(OfferMoreScreen, { vm, onNavigate });
  const back = Array.from(document.querySelectorAll("a")).find(
    (a) => a.getAttribute("href") === "/clients/nomsa-beauty",
  );
  assert.ok(back);
  fireEvent.click(back);
  assert.deepEqual(paths, ["/clients/nomsa-beauty"]);
});

test("a known add-on takes the portal's words, a new one takes the server's name", () => {
  const posting = vm.addons[0] as OfferMoreVm["addons"][number];
  assert.equal(addonName(posting), "We post for you");
  assert.equal(
    addonName({ ...posting, code: "future_addon", name: "Future thing" }),
    "Future thing",
  );
});

test("a period across two months names both months", () => {
  assert.match(
    periodText("2026-11-28", "2026-12-25"),
    /^28 .*Nov.* to 25 .*Dec/,
  );
  assert.equal(periodText("2026-12-08", "2026-12-25"), "8 to 25 December");
});
