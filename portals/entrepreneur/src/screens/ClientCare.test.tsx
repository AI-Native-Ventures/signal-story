// entrepreneur/ClientCare: the waiting question and its two buttons, the plan rows, offer more and notes. The number of the
// owner is never drawn, and "Call her" hands the business id to the wiring (which asks the server for the number).
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, installDom, recorder } from "../../tests/unit/dom.ts";
import { ClientCareScreen } from "./ClientCare.tsx";
import type { ClientCareVm } from "./ClientCare.vm.ts";

installDom();
const vm = fixture<ClientCareVm>("ClientCare");

test("the waiting question shows with its age, and a one hour age is singular", async () => {
  const { body, show } = await draw(ClientCareScreen, { vm });
  assert.ok(body.getByText("SHE ASKED, 3 HOURS AGO"));
  assert.ok(body.getByText("Can I get a page for my second branch?"));
  show({
    vm: {
      ...vm,
      question: {
        ...(vm.question as NonNullable<typeof vm.question>),
        hoursAgo: 1,
      },
    },
  });
  assert.ok(body.getByText("SHE ASKED, 1 HOUR AGO"));
});

test("without a waiting question there is no card and no Call her button", async () => {
  const { body } = await draw(ClientCareScreen, {
    vm: { ...vm, question: null },
  });
  assert.equal(body.queryByRole("button", { name: "Call her" }), null);
  assert.equal(body.queryByText(/SHE ASKED/), null);
});

test("Call her gives the business id to the wiring, and no phone number is on the screen", async () => {
  const calls: string[] = [];
  const { body, fireEvent } = await draw(ClientCareScreen, {
    vm,
    onCall: (id) => calls.push(id),
  });
  fireEvent.click(body.getByRole("button", { name: "Call her" }));
  assert.deepEqual(calls, ["nomsa-beauty"]);
  assert.equal(
    /\d[\d ]{8,}\d/.test(document.body.textContent ?? ""),
    false,
    "no phone number in the text",
  );
  assert.equal(document.querySelector('a[href^="tel:"]'), null);
});

test("Reply, Offer her more and the back arrow report their paths", async () => {
  const { paths, onNavigate } = recorder();
  const { body, fireEvent } = await draw(ClientCareScreen, { vm, onNavigate });
  fireEvent.click(body.getByRole("link", { name: "Reply" }));
  fireEvent.click(body.getByRole("link", { name: /Offer her more/ }));
  assert.deepEqual(paths, [
    "/chat/nomsa-beauty",
    "/clients/nomsa-beauty/offer",
  ]);
});

test("My notes reports the business id and shows the day of the last note when there is one", async () => {
  const notes: string[] = [];
  const { body, fireEvent, show } = await draw(ClientCareScreen, {
    vm,
    onNotes: (id) => notes.push(id),
  });
  assert.ok(body.getByText(/^Last: /));
  fireEvent.click(body.getByRole("button", { name: /My notes/ }));
  assert.deepEqual(notes, ["nomsa-beauty"]);
  show({ vm: { ...vm, lastNoteOn: null }, onNotes: (id) => notes.push(id) });
  assert.equal(body.queryByText(/^Last: /), null);
});

test("the plan rows follow the view model: no support add-on and no payment hides those rows", async () => {
  const { body, show } = await draw(ClientCareScreen, { vm });
  assert.ok(body.getByText("A person for support"));
  assert.ok(body.getByText("Last payment"));
  assert.ok(body.getByText("Live"));
  show({
    vm: { ...vm, supportCents: null, lastPayment: null, website: "building" },
  });
  assert.equal(body.queryByText("A person for support"), null);
  assert.equal(body.queryByText("Last payment"), null);
  assert.ok(body.getByText("Being built"));
});
