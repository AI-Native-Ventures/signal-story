// entrepreneur/QuerySent: what was sent, the three steps that follow, what is on record now, and Back to my clients.
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, installDom, recorder } from "../../tests/unit/dom.ts";
import { QuerySentScreen } from "./QuerySent.tsx";
import type { QuerySentVm } from "./QuerySent.vm.ts";

installDom();
const vm = fixture<QuerySentVm>("QuerySent");

test("the sent step, the promise and the record follow the view model", async () => {
  const { body } = await draw(QuerySentScreen, { vm });
  assert.ok(
    body.getByRole("heading", { level: 1, name: "We have your question" }),
  );
  assert.ok(body.getByText("Jozi Glass: the yes to a preview."));
  assert.ok(body.getByText("Sent"));
  assert.ok(body.getByText("We check the calls and messages"));
  assert.ok(body.getByText("Within 2 working days"));
  assert.ok(body.getByText("You get the answer here"));
  assert.ok(body.getByText("Signal Story got the yes"));
  assert.ok(body.getByText("Your call"));
  assert.ok(body.getByText("2 December, 4 minutes"));
});

test("no evidence on record hides the call row, and nobody holds the step as it stands", async () => {
  const { body } = await draw(QuerySentScreen, {
    vm: {
      ...vm,
      step: "got_payment",
      onRecord: "nobody",
      evidence: null,
      answerWithinDays: 3,
    },
  });
  assert.ok(body.getByText("Jozi Glass: the payment."));
  assert.ok(body.getByText("Nobody yet"));
  assert.ok(body.getByText("Within 3 working days"));
  assert.equal(body.queryByText("Your call"), null);
});

test("Back to my clients goes to the clients page", async () => {
  const { paths, onNavigate } = recorder();
  const { body, fireEvent } = await draw(QuerySentScreen, { vm, onNavigate });
  fireEvent.click(body.getByRole("link", { name: "Back to my clients" }));
  assert.deepEqual(paths, ["/clients"]);
});
