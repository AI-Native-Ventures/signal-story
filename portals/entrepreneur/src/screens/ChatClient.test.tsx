// entrepreneur/ChatClient behaviour: the client flavour of the same chat (own right, owner left, Today), "Offer her
// more" opening the offer page, and "Pass to Signal Story" asking first and posting once. The pixels and the exact
// copy are checked by `pnpm -C portals/entrepreneur test:screens` (visual entry entrepreneur/ChatClient).
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { domPage, fixture, testing } from "../../tests/unit/callDom.ts";
import type { ChatVm } from "./Chat.vm.ts";

const board = fixture<ChatVm>("ChatClient");
const vmWith = (patch: Partial<ChatVm>): ChatVm => ({ ...board, ...patch });

const page = domPage();
before(() => page.install());
afterEach(() => page.cleanup());
after(() => page.close());

type Props = {
  onSendMessage?: (text: string) => Promise<void> | void;
  onQuickAction?: (kind: string) => Promise<void> | void;
  onNavigate?: (href: string, event: { preventDefault(): void }) => void;
};

async function draw(vm: ChatVm, props: Props = {}) {
  const lib = await testing();
  const { ChatClientScreen } = await import("./ChatClient.tsx");
  const view = lib.render(
    lib.createElement(ChatClientScreen, { vm, ...props }),
  );
  return {
    ...view,
    fireEvent: lib.fireEvent,
    act: lib.act,
    body: lib.within(document.body),
  };
}

const threadFroms = () =>
  [...document.querySelectorAll(".ss-chat-message")].map((el) =>
    el.getAttribute("data-from"),
  );

test("the board: who she is, Today, owner left and own right, clock times", async () => {
  const { body } = await draw(board);
  assert.ok(body.getByText("Nomsa"));
  assert.ok(body.getByText("Nomsa Beauty. You look after her."));
  assert.ok(body.getByText("Today"));
  assert.deepEqual(threadFroms(), ["them", "me", "them"]);
  assert.ok(body.getByText("08:05"));
  assert.ok(body.getByText("11:10"));
  assert.ok(body.getByPlaceholderText("Write to Nomsa"));
});

test("Offer her more is a link to the offer page and reports the click", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await draw(board, {
    onNavigate: (href, event) => {
      seen.push(href);
      event.preventDefault();
    },
  });
  const offer = body.getByRole("link", { name: "Offer her more" });
  assert.equal(offer.getAttribute("href"), "/clients/b-24/offer");
  fireEvent.click(offer);
  assert.deepEqual(seen, ["/clients/b-24/offer"]);
  assert.equal(board.offerHref, "/clients/b-24/offer");
});

test("pass asks first: opening the sheet posts nothing, Close posts nothing", async () => {
  const kinds: string[] = [];
  const { body, fireEvent, act } = await draw(board, {
    onQuickAction: (kind) => void kinds.push(kind),
  });
  await act(async () => {
    fireEvent.click(body.getByRole("button", { name: "Pass to Signal Story" }));
  });
  assert.deepEqual(kinds, []);
  const dialog = body.getByRole("dialog");
  assert.match(dialog.textContent ?? "", /Pass her to Signal Story\?/);
  await act(async () => {
    fireEvent.click(body.getByRole("button", { name: "Close" }));
  });
  assert.deepEqual(kinds, []);
  assert.equal(body.queryByRole("dialog"), null);
});

test("pass confirmed posts once, even on a second tap while the post is out, and the sheet closes", async () => {
  const kinds: string[] = [];
  let release: (() => void) | null = null;
  const { body, fireEvent, act } = await draw(board, {
    onQuickAction: (kind) => {
      kinds.push(kind);
      return new Promise<void>((resolve) => {
        release = resolve;
      });
    },
  });
  await act(async () => {
    fireEvent.click(body.getByRole("button", { name: "Pass to Signal Story" }));
  });
  const confirm = body.getByRole("button", { name: "Pass to Signal Story" });
  // The pill and the confirm now share the name; the confirm is the one inside the dialog.
  const dialogConfirm = [
    ...document.querySelectorAll('[role="dialog"] button'),
  ].find((b) => b.textContent === "Pass to Signal Story");
  assert.ok(dialogConfirm);
  await act(async () => {
    fireEvent.click(dialogConfirm);
    fireEvent.click(dialogConfirm);
  });
  assert.deepEqual(kinds, ["pass"]);
  await act(async () => {
    release?.();
  });
  assert.deepEqual(kinds, ["pass"]);
  assert.equal(body.queryByRole("dialog"), null);
  assert.ok(confirm);
});

test("a pass that fails keeps the sheet open, says so, and the confirm is still there", async () => {
  let calls = 0;
  const { body, fireEvent, act } = await draw(board, {
    onQuickAction: () => {
      calls += 1;
      throw new Error("offline");
    },
  });
  await act(async () => {
    fireEvent.click(body.getByRole("button", { name: "Pass to Signal Story" }));
  });
  const dialogConfirm = [
    ...document.querySelectorAll('[role="dialog"] button'),
  ].find((b) => b.textContent === "Pass to Signal Story");
  assert.ok(dialogConfirm);
  await act(async () => {
    fireEvent.click(dialogConfirm);
  });
  assert.equal(calls, 1);
  assert.ok(body.getByRole("dialog"));
  assert.ok(body.getByText(/could not pass her/));
});

test("sending a message works the same here: trimmed once, box clears", async () => {
  const sent: string[] = [];
  const { body, fireEvent, act } = await draw(board, {
    onSendMessage: (text) => void sent.push(text),
  });
  const box = body.getByLabelText("Message");
  await act(async () => {
    fireEvent.change(box, { target: { value: "  Morning Nomsa.  " } });
    fireEvent.click(body.getByRole("button", { name: "Send" }));
  });
  assert.deepEqual(sent, ["Morning Nomsa."]);
  assert.equal((box as HTMLInputElement).value, "");
});

test("a new view model moves the thread and the offer link with it", async () => {
  const { body } = await draw(
    vmWith({ offerHref: "/clients/b-99/offer", business: "Other Salon" }),
  );
  assert.ok(body.getByText("Other Salon. You look after her."));
  assert.equal(
    body.getByRole("link", { name: "Offer her more" }).getAttribute("href"),
    "/clients/b-99/offer",
  );
});
