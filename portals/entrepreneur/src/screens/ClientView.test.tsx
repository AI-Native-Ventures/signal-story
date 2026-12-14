// entrepreneur/ClientView: the share and the steps come from the view model, a step she does not hold says so, the last
// payment row only shows when there is one, and the two links (back, ask about this) report their paths.
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, installDom, recorder } from "../../tests/unit/dom.ts";
import { ClientViewScreen } from "./ClientView.tsx";
import type { ClientViewVm } from "./ClientView.vm.ts";

installDom();
const vm = fixture<ClientViewVm>("ClientView");

test("the name, what she earns and the share come from the view model", async () => {
  const { body } = await draw(ClientViewScreen, { vm });
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Mzansi Braai Spot",
  );
  assert.ok(body.getByText("R100 a month"));
  assert.ok(body.getByText("20%"));
  assert.ok(body.getByText("R500 a month"), "what the business pays");
});

test("the three steps show who holds each one, and a step not on her record says so", async () => {
  const { body, show } = await draw(ClientViewScreen, { vm });
  assert.ok(body.getByText("Signal Story found it"));
  assert.equal(body.getAllByText(/^Your call on /).length, 2);
  show({
    vm: {
      ...vm,
      steps: vm.steps.map((s, i) => (i === 1 ? { ...s, credit: null } : s)),
    },
  });
  assert.ok(body.getByText("Not on your record"));
  assert.equal(
    body.getAllByText(/^Your call on /).length,
    1,
    "the new view model replaced the old line",
  );
});

test("a message step names the chat message, not a call", async () => {
  const { body } = await draw(ClientViewScreen, {
    vm: {
      ...vm,
      steps: [{ step: "got_yes", credit: { kind: "chat", on: "2026-11-12" } }],
    },
  });
  assert.ok(body.getByText(/^Your message on /));
});

test("the last payment row shows only when there is a payment, and looked-after-by names the person or Signal Story", async () => {
  const { body, show } = await draw(ClientViewScreen, { vm });
  assert.ok(body.getByText("Last payment"));
  assert.ok(body.getByText("Signal Story", { selector: "span" }));
  show({
    vm: { ...vm, lastPayment: null, lookedAfterBy: { name: "Zanele K." } },
  });
  assert.equal(body.queryByText("Last payment"), null);
  assert.ok(body.getByText("Zanele K."));
});

test("the back arrow goes to the clients, and Something wrong goes to this client's query page", async () => {
  const { paths, onNavigate } = recorder();
  const { body, fireEvent } = await draw(ClientViewScreen, { vm, onNavigate });
  fireEvent.click(body.getByRole("link", { name: /Something wrong/ }));
  assert.deepEqual(paths, ["/clients/mzansi-braai-spot/query"]);
  fireEvent.click(
    body
      .getAllByRole("link")
      .find(
        (a) => a.getAttribute("href") === "/clients" && !a.textContent,
      ) as HTMLElement,
  );
  assert.equal(paths[1], "/clients");
});
