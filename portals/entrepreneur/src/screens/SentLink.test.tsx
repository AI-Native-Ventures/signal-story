// entrepreneur/SentLink behaviour: the resend is one call per tap and none for 5 seconds after it, a failed resend lets the
// next tap through, and the time shown is the Johannesburg clock. The pixels and the exact copy are checked by
// `pnpm -C portals/entrepreneur test:screens` (visual entry entrepreneur/SentLink).
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { domPage, fixture, testing } from "../../tests/unit/callDom.ts";
import { SEND_LINK_COOLDOWN_MS } from "./callCooldown.ts";
import type { SentLinkVm } from "./SentLink.vm.ts";

const board = fixture<SentLinkVm>("SentLink");

const page = domPage();
before(() => page.install());
afterEach(() => page.cleanup());
after(() => page.close());

type Props = {
  onResend?: () => Promise<void> | void;
  resending?: boolean;
  resendFailed?: boolean;
  onNavigate?: (href: string, event: { preventDefault(): void }) => void;
};

async function draw(vm: SentLinkVm, props: Props = {}) {
  const lib = await testing();
  const { SentLinkScreen } = await import("./SentLink.tsx");
  const view = lib.render(lib.createElement(SentLinkScreen, { vm, ...props }));
  return {
    ...view,
    fireEvent: lib.fireEvent,
    act: lib.act,
    body: lib.within(document.body),
  };
}

type Body = Awaited<ReturnType<typeof draw>>["body"];
const resendButton = (body: Body) =>
  body.getByRole("button", { name: "Send the link again" });
const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

test("the board: who it went to, the clock time, the message as sent and the three steps", async () => {
  const { body } = await draw(board);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Link sent to Ma Dlamini",
  );
  assert.ok(body.getByText("In her Signal Story chat, 09:40."));
  assert.ok(
    body.getByText(
      /Here is the link to start your website and posts for R500 a month\./,
    ),
  );
  assert.equal(body.getByText("Start my plan").tagName, "B");
  assert.ok(body.getByText("Link sent"));
  assert.ok(body.getByText("She pays"));
  assert.ok(body.getByText("You earn R50 a month"));
  assert.equal(document.querySelectorAll("ol > li").length, 3);
});

test("the time is the Johannesburg clock, whatever the zone the instant is written in", async () => {
  const { body } = await draw({ ...board, sentAt: "2026-12-08T07:40:00Z" });
  assert.ok(body.getByText("In her Signal Story chat, 09:40."));
});

test("Back to my calls is a link to the calls page and reports the click", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await draw(board, {
    onNavigate: (href, event) => {
      seen.push(href);
      event.preventDefault();
    },
  });
  const link = body.getByRole("link", { name: "Back to my calls" });
  assert.equal(link.getAttribute("href"), "/calls");
  fireEvent.click(link);
  assert.deepEqual(seen, ["/calls"]);
});

test("resend: one call per tap, and a second tap inside the cooldown does nothing", async () => {
  let calls = 0;
  const { body, fireEvent, act } = await draw(board, {
    onResend: () => void calls++,
  });
  await act(async () => {
    fireEvent.click(resendButton(body));
  });
  await act(async () => {
    fireEvent.click(resendButton(body));
    fireEvent.click(resendButton(body));
  });
  assert.equal(calls, 1);
  assert.equal(resendButton(body).getAttribute("aria-disabled"), "true");
});

test("resend: two taps in the same batch post only once", async () => {
  let calls = 0;
  const { body, fireEvent, act } = await draw(board, {
    onResend: () => void calls++,
  });
  await act(async () => {
    fireEvent.click(resendButton(body));
    fireEvent.click(resendButton(body));
  });
  assert.equal(calls, 1);
});

test("the cooldown is 5 seconds and the button works again after it", async () => {
  assert.equal(SEND_LINK_COOLDOWN_MS, 5000);
  const real = globalThis.setTimeout;
  let fire: (() => void) | null = null;
  let delay = -1;
  // Hold the cooldown timer so the test does not sit for 5 real seconds, and check it asks for exactly 5000.
  globalThis.setTimeout = ((fn: () => void, ms?: number) => {
    if (ms === SEND_LINK_COOLDOWN_MS) {
      fire = fn;
      delay = ms;
      return 0 as unknown as ReturnType<typeof setTimeout>;
    }
    return real(fn, ms);
  }) as typeof setTimeout;
  try {
    let calls = 0;
    const { body, fireEvent, act } = await draw(board, {
      onResend: () => void calls++,
    });
    await act(async () => {
      fireEvent.click(resendButton(body));
    });
    assert.equal(delay, 5000);
    assert.equal(resendButton(body).getAttribute("aria-disabled"), "true");
    await act(async () => {
      fire?.();
    });
    assert.equal(resendButton(body).getAttribute("aria-disabled"), null);
    await act(async () => {
      fireEvent.click(resendButton(body));
    });
    assert.equal(calls, 2);
  } finally {
    globalThis.setTimeout = real;
  }
});

test("a resend that fails sent nothing: the next tap goes straight through", async () => {
  let calls = 0;
  const { body, fireEvent, act } = await draw(board, {
    onResend: async () => {
      calls++;
      throw new Error("offline");
    },
  });
  await act(async () => {
    fireEvent.click(resendButton(body));
    await wait(0);
  });
  assert.equal(resendButton(body).getAttribute("aria-disabled"), null);
  await act(async () => {
    fireEvent.click(resendButton(body));
    await wait(0);
  });
  assert.equal(calls, 2);
});

test("while the post is out the button ignores taps; a failed resend says so", async () => {
  let calls = 0;
  const first = await draw(board, {
    onResend: () => void calls++,
    resending: true,
  });
  first.fireEvent.click(resendButton(first.body));
  assert.equal(calls, 0);
  first.unmount();
  const { body } = await draw(board, { resendFailed: true });
  assert.ok(body.getByText(/could not send the link again/));
});
