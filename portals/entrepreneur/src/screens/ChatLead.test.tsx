// entrepreneur/ChatLead behaviour: own messages right and the owner's left, the day pill and clock times, the keyset
// page (newest 30, then older by `before` without reordering), a failed send keeping its text, a server-filtered body
// rendered as it arrived, and the two quick actions (send_link waits 5 seconds). The pixels and the exact copy are
// checked by `pnpm -C portals/entrepreneur test:screens` (visual entry entrepreneur/ChatLead).
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { domPage, fixture, testing } from "../../tests/unit/callDom.ts";
import {
  type ChatItemVm,
  type ChatMessageVm,
  type ChatVm,
  beforeCursor,
  mergeOlderPage,
} from "./Chat.vm.ts";
import { SEND_LINK_COOLDOWN_MS } from "./callCooldown.ts";

const board = fixture<ChatVm>("ChatLead");
const vmWith = (patch: Partial<ChatVm>): ChatVm => ({ ...board, ...patch });
const msg = (
  id: string,
  patch: Partial<ChatMessageVm> = {},
): ChatMessageVm => ({
  kind: "message",
  id,
  from: "them",
  body: `body ${id}`,
  at: "2026-12-08T09:00:00+02:00",
  ...patch,
});

const page = domPage();
before(() => page.install());
afterEach(() => page.cleanup());
after(() => page.close());

type Props = {
  onSendMessage?: (text: string) => Promise<void> | void;
  sending?: boolean;
  onQuickAction?: (kind: string) => Promise<void> | void;
  onLoadOlder?: (before: string) => void;
  loadingOlder?: boolean;
  onNavigate?: (href: string, event: { preventDefault(): void }) => void;
};

async function draw(vm: ChatVm, props: Props = {}) {
  const lib = await testing();
  const { ChatLeadScreen } = await import("./ChatLead.tsx");
  const view = lib.render(lib.createElement(ChatLeadScreen, { vm, ...props }));
  const show = (next: ChatVm, nextProps: Props = props) =>
    view.rerender(
      lib.createElement(ChatLeadScreen, { vm: next, ...nextProps }),
    );
  return {
    ...view,
    show,
    fireEvent: lib.fireEvent,
    act: lib.act,
    body: lib.within(document.body),
  };
}

const threadFroms = () =>
  [...document.querySelectorAll(".ss-chat-message")].map((el) =>
    el.getAttribute("data-from"),
  );

test("the board: who she is, Today, own right and owner left, clock times and the WhatsApp notice", async () => {
  const { body } = await draw(board);
  assert.ok(body.getByText("Ma Dlamini"));
  assert.ok(body.getByText("Corner Bakery. She sees this in her preview."));
  assert.ok(body.getByText("Today"));
  assert.ok(body.getByText("WhatsApp told her she has a message"));
  assert.deepEqual(threadFroms(), ["me", "them", "me", "them"]);
  assert.ok(body.getByText("09:12"));
  assert.ok(body.getByText("09:31"));
  assert.ok(
    body.getByText(
      "Hi Ma Dlamini, it is Thabo from Signal Story. Your website preview is ready. Have a look and tell me what you think.",
    ),
  );
  const times = [...document.querySelectorAll("time")].map((el) =>
    el.getAttribute("datetime"),
  );
  assert.deepEqual(times, [
    "2026-12-08T09:12",
    "2026-12-08T09:31",
    "2026-12-08T09:33",
    "2026-12-08T09:38",
  ]);
});

test("the day pill follows the Johannesburg day: another day is a date, an older day gets its own pill", async () => {
  const { body, show } = await draw(
    vmWith({ now: "2026-12-09T08:00:00+02:00" }),
  );
  assert.ok(body.getByText("8 December"));
  assert.equal(body.queryByText("Today"), null);
  show(
    vmWith({
      items: [
        msg("m-old", { at: "2026-12-07T18:00:00+02:00" }),
        msg("m-new", { at: "2026-12-08T07:00:00Z" }),
      ],
    }),
  );
  // 07:00Z is 09:00 in Johannesburg on the 8th: the second pill is Today, the first is the 7th.
  assert.ok(body.getByText("7 December"));
  assert.ok(body.getByText("Today"));
  assert.ok(body.getByText("09:00"));
});

test("the datetime attribute is the Johannesburg wall time, whatever zone the instant is written in", async () => {
  const items: ChatItemVm[] = [
    msg("m-1", { at: "2026-12-08T07:12:00Z", body: "written in UTC" }),
  ];
  const { body } = await draw(vmWith({ items }));
  assert.ok(body.getByText("09:12"));
  const time = document.querySelector("time");
  assert.equal(time?.getAttribute("datetime"), "2026-12-08T09:12");
});

test("a body the server already filtered renders as it arrived, and the renderer builds no number or tel link", async () => {
  const items: ChatItemVm[] = [
    msg("m-1", { body: "call me on [number hidden]" }),
  ];
  const { body, container } = await draw(vmWith({ items }));
  assert.ok(body.getByText("call me on [number hidden]"));
  assert.equal(container.querySelector('a[href^="tel:"]'), null);
  assert.equal(/\d{3}[\s-]\d{3}/.test(container.textContent ?? ""), false);
});

test("mergeOlderPage: older goes first, order kept, an id already shown is never drawn twice", () => {
  const current = [msg("m3"), msg("m4")];
  const older = [msg("m1"), msg("m2")];
  assert.deepEqual(
    mergeOlderPage(current, older).map((i) => i.id),
    ["m1", "m2", "m3", "m4"],
  );
  assert.deepEqual(
    mergeOlderPage(current, [msg("m2"), msg("m3")]).map((i) => i.id),
    ["m2", "m3", "m4"],
  );
  assert.deepEqual(
    mergeOlderPage([], older).map((i) => i.id),
    ["m1", "m2"],
  );
});

test("beforeCursor is the oldest message on screen, skipping a notice at the top", () => {
  const items: ChatItemVm[] = [
    { kind: "notice", id: "n-1", text: "WhatsApp told her she has a message" },
    msg("m2"),
    msg("m3"),
  ];
  assert.equal(beforeCursor(items), "m2");
  assert.equal(beforeCursor([]), null);
  assert.equal(beforeCursor([{ kind: "notice", id: "n-1", text: "x" }]), null);
});

test("Show older messages asks once with the before cursor, and the merged page stays in order", async () => {
  const asked: string[] = [];
  const { body, fireEvent, act, show } = await draw(
    vmWith({ hasOlder: true }),
    { onLoadOlder: (before) => void asked.push(before) },
  );
  await act(async () => {
    fireEvent.click(body.getByRole("button", { name: "Show older messages" }));
  });
  assert.deepEqual(asked, ["m-1"]);
  const older: ChatItemVm[] = [
    msg("m-0", { from: "me", at: "2026-12-08T08:58:00+02:00" }),
  ];
  show(vmWith({ items: mergeOlderPage(board.items, older), hasOlder: false }));
  assert.deepEqual(threadFroms(), ["me", "me", "them", "me", "them"]);
  assert.equal(
    body.queryByRole("button", { name: "Show older messages" }),
    null,
  );
});

test("send: the text goes trimmed once and the box clears; Enter sends too", async () => {
  const sent: string[] = [];
  const { body, fireEvent, act } = await draw(board, {
    onSendMessage: (text) => void sent.push(text),
  });
  const box = body.getByLabelText("Message");
  await act(async () => {
    fireEvent.change(box, { target: { value: "  Thank you, Ma.  " } });
  });
  await act(async () => {
    fireEvent.click(body.getByRole("button", { name: "Send" }));
  });
  assert.deepEqual(sent, ["Thank you, Ma."]);
  assert.equal((box as HTMLInputElement).value, "");
  await act(async () => {
    fireEvent.change(box, { target: { value: "One more" } });
    fireEvent.keyDown(box, { key: "Enter" });
  });
  assert.deepEqual(sent, ["Thank you, Ma.", "One more"]);
});

test("a failed send keeps the text and shows the error; the next tap tries again", async () => {
  let fail = true;
  const sent: string[] = [];
  const { body, fireEvent, act } = await draw(board, {
    onSendMessage: (text) => {
      sent.push(text);
      if (fail) throw new Error("offline");
    },
  });
  const box = body.getByLabelText("Message");
  await act(async () => {
    fireEvent.change(box, { target: { value: "Still here?" } });
    fireEvent.click(body.getByRole("button", { name: "Send" }));
  });
  assert.equal((box as HTMLInputElement).value, "Still here?");
  assert.ok(body.getByText(/could not send your message/));
  fail = false;
  await act(async () => {
    fireEvent.click(body.getByRole("button", { name: "Send" }));
  });
  assert.deepEqual(sent, ["Still here?", "Still here?"]);
  assert.equal((box as HTMLInputElement).value, "");
  assert.equal(body.queryByText(/could not send your message/), null);
});

test("send_link posts once per tap and waits 5 seconds; ask_photos posts on its tap", async () => {
  assert.equal(SEND_LINK_COOLDOWN_MS, 5000);
  const real = globalThis.setTimeout;
  let fire: (() => void) | null = null;
  let delay = -1;
  globalThis.setTimeout = ((fn: () => void, ms?: number) => {
    if (ms === SEND_LINK_COOLDOWN_MS) {
      fire = fn;
      delay = ms;
      return 0 as unknown as ReturnType<typeof setTimeout>;
    }
    return real(fn, ms);
  }) as typeof setTimeout;
  try {
    const kinds: string[] = [];
    const { body, fireEvent, act } = await draw(board, {
      onQuickAction: (kind) => void kinds.push(kind),
    });
    const link = body.getByRole("button", { name: "Send the link to start" });
    await act(async () => {
      fireEvent.click(link);
      fireEvent.click(link);
    });
    assert.deepEqual(kinds, ["send_link"]);
    assert.equal(delay, 5000);
    assert.equal(link.getAttribute("aria-disabled"), "true");
    await act(async () => {
      fire?.();
    });
    assert.equal(link.getAttribute("aria-disabled"), null);
    await act(async () => {
      fireEvent.click(body.getByRole("button", { name: "Ask for photos" }));
    });
    assert.deepEqual(kinds, ["send_link", "ask_photos"]);
  } finally {
    globalThis.setTimeout = real;
  }
});

test("ask_photos: two taps in the same batch post only once", async () => {
  const kinds: string[] = [];
  const { body, fireEvent, act } = await draw(board, {
    onQuickAction: (kind) => void kinds.push(kind),
  });
  const button = body.getByRole("button", { name: "Ask for photos" });
  await act(async () => {
    fireEvent.click(button);
    fireEvent.click(button);
  });
  assert.deepEqual(kinds, ["ask_photos"]);
});

test("a failed quick action says so and lets the next tap through at once", async () => {
  let calls = 0;
  const { body, fireEvent, act } = await draw(board, {
    onQuickAction: () => {
      calls += 1;
      if (calls === 1) throw new Error("offline");
    },
  });
  const link = body.getByRole("button", { name: "Send the link to start" });
  await act(async () => {
    fireEvent.click(link);
  });
  assert.ok(body.getByText(/could not do that/));
  assert.equal(link.getAttribute("aria-disabled"), null);
  await act(async () => {
    fireEvent.click(link);
  });
  assert.equal(calls, 2);
});

test("the back arrow and the call icon report onNavigate, and follow a new view model", async () => {
  const seen: string[] = [];
  const onNavigate = (href: string, event: { preventDefault(): void }) => {
    seen.push(href);
    event.preventDefault();
  };
  const { body, fireEvent, show } = await draw(board, { onNavigate });
  fireEvent.click(body.getByRole("link", { name: "Back" }));
  fireEvent.click(body.getByRole("link", { name: "Call" }));
  assert.deepEqual(seen, ["/calls/c-41", "/calls/c-41"]);
  show(vmWith({ backHref: "/calls", callHref: "/calls/c-99" }), { onNavigate });
  assert.equal(
    body.getByRole("link", { name: "Call" }).getAttribute("href"),
    "/calls/c-99",
  );
});

test("a different business starts the box over; the same one keeps what was typed", async () => {
  const { body, fireEvent, act, show } = await draw(board);
  const box = body.getByLabelText("Message");
  await act(async () => {
    fireEvent.change(box, { target: { value: "unsent" } });
  });
  show(vmWith({}));
  assert.equal(
    (body.getByLabelText("Message") as HTMLInputElement).value,
    "unsent",
  );
  show(vmWith({ businessId: "b-99", ownerName: "Other Person", draft: "" }));
  assert.equal((body.getByLabelText("Message") as HTMLInputElement).value, "");
  assert.ok(body.getByPlaceholderText("Write to Other Person"));
});
