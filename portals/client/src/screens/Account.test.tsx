// client/Account behaviour: the four rows say where they go, their second lines follow the view model (people, notices,
// language), and a press goes to the router. The pixels and copy: test:screens (client/Account).
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, setupDom } from "../../tests/unit/screen-dom.ts";
import type { AccountVm } from "./Account.vm.ts";

const vm = fixture<AccountVm>("Account");
setupDom();

async function open(props: Record<string, unknown> = {}, v: AccountVm = vm) {
  const { AccountScreen } = await import("./Account.tsx");
  const view = await draw(AccountScreen, { vm: v, ...props });
  return {
    ...view,
    show: (next: AccountVm) => view.show({ vm: next, ...props } as never),
  };
}

const rows = () =>
  [...document.querySelectorAll("main a.ss-list-row")].map(
    (row) => row.textContent,
  );

test("account_rows: who can sign in, notices, language and the terms, each with its line", async () => {
  const { body } = await open();
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "My account",
  );
  assert.ok(body.getByText("Kasi Coals, 082 555 0142"));
  assert.deepEqual(rows(), [
    "Who can sign inYou and 1 other person",
    "WhatsApp noticesOn for messages, posts and payments",
    "LanguageEnglish",
    "The termsIn plain words",
  ]);
});

test("each row is a link to its own page", async () => {
  const { body } = await open();
  const href = (name: RegExp) =>
    body.getByRole("link", { name }).getAttribute("href");
  assert.equal(href(/Who can sign in/), "/people");
  assert.equal(href(/WhatsApp notices/), "/notices");
  assert.equal(href(/Language/), "/language");
  assert.equal(href(/The terms/), "/terms");
});

test("a press goes to the router with the row's name", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await open({
    onNavigate: (target: string, event: { preventDefault(): void }) => {
      seen.push(target);
      event.preventDefault();
    },
  });
  fireEvent.click(body.getByRole("link", { name: /Who can sign in/ }));
  fireEvent.click(body.getByRole("link", { name: /WhatsApp notices/ }));
  fireEvent.click(body.getByRole("link", { name: /Language/ }));
  fireEvent.click(body.getByRole("link", { name: /The terms/ }));
  assert.deepEqual(seen, ["people", "notices", "language", "terms"]);
});

test("the second lines follow a new view model", async () => {
  const { show } = await open();
  show({
    ...vm,
    otherPeople: 0,
    notices: {
      messages: false,
      posts: false,
      payments: false,
      changes: false,
    },
    language: "fr",
  });
  assert.deepEqual(rows(), [
    "Who can sign inJust you",
    "WhatsApp noticesAll off",
    "LanguageFrançais",
    "The termsIn plain words",
  ]);
  show({
    ...vm,
    otherPeople: 3,
    notices: { messages: true, posts: false, payments: false, changes: true },
  });
  assert.equal(rows()[0], "Who can sign inYou and 3 other people");
  assert.equal(rows()[1], "WhatsApp noticesOn for messages and changes");
  show({
    ...vm,
    notices: { messages: false, posts: false, payments: true, changes: false },
  });
  assert.equal(rows()[1], "WhatsApp noticesOn for payments");
});
