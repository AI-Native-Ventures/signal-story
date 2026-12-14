// entrepreneur/Main (Apply) behaviour: the numbers come from the view model, both buttons are links that call the router's
// handlers. The pixels and the exact copy are checked by `pnpm -C portals/entrepreneur test:screens` (entrepreneur/Main).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { installDom, testing } from "../../tests/unit/entry/dom-kit.ts";
import type { ApplyVm } from "./Apply.vm.ts";

const fixture: ApplyVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/entrepreneur/Main.json",
    ),
    "utf8",
  ),
);

installDom();

type Click = (event: { type: string; preventDefault(): void }) => void;

async function draw(
  vm: ApplyVm,
  handlers: { onApply?: Click; onSignIn?: Click } = {},
) {
  const { render, within, fireEvent } = await testing();
  const { ApplyScreen } = await import("./Apply.tsx");
  const view = render(<ApplyScreen vm={vm} {...handlers} />);
  return { ...view, fireEvent, body: within(document.body), ApplyScreen };
}

test("the three lines carry the numbers of the view model", async () => {
  const { body, rerender, ApplyScreen } = await draw(fixture);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Earn by getting local businesses online",
  );
  assert.deepEqual(
    body.getAllByRole("listitem").map((li) => li.textContent),
    [
      "10% a month for each step you win, up to 30%",
      "R200 a month for each client you look after",
      "From your phone, in your own hours",
    ],
  );
  rerender(
    <ApplyScreen
      vm={{
        ...fixture,
        stepPercent: "12%",
        maxPercent: "36%",
        supportPay: "R250",
      }}
    />,
  );
  assert.deepEqual(
    body.getAllByRole("listitem").map((li) => li.textContent),
    [
      "12% a month for each step you win, up to 36%",
      "R250 a month for each client you look after",
      "From your phone, in your own hours",
    ],
  );
});

test("Apply and I already work with Signal Story are links to the view model's pages and call the handlers", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await draw(fixture, {
    onApply: (event) => {
      seen.push(`apply ${event.type}`);
      event.preventDefault();
    },
    onSignIn: (event) => {
      seen.push(`signin ${event.type}`);
      event.preventDefault();
    },
  });
  const apply = body.getByRole("link", { name: "Apply" });
  const signIn = body.getByRole("link", {
    name: "I already work with Signal Story",
  });
  assert.equal(apply.getAttribute("href"), "/join/about");
  assert.equal(signIn.getAttribute("href"), "/sign-in");
  fireEvent.click(apply);
  fireEvent.click(signIn);
  assert.deepEqual(seen, ["apply click", "signin click"]);
});
