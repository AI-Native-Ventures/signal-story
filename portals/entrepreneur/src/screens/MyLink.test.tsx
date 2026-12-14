// entrepreneur/MyLink: her link, Copy (becomes Copied for 2 seconds, only once the copy succeeded), Share on WhatsApp
// through wa.me, and the businesses she brought in with their stage.
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, installDom, recorder } from "../../tests/unit/dom.ts";
import { MyLinkScreen } from "./MyLink.tsx";
import {
  COPIED_MS,
  type MyLinkVm,
  linkUrl,
  whatsappShareUrl,
} from "./MyLink.vm.ts";

installDom();
const vm = fixture<MyLinkVm>("MyLink");

test("her link, the share address and the brought-in rows follow the view model", async () => {
  const { body } = await draw(MyLinkScreen, { vm });
  assert.ok(body.getByText("signalstory.co.za/t/thabo"));
  assert.ok(body.getByText("You earn 30% a month when they join through you."));
  const share = body.getByRole("link", {
    name: /Share on WhatsApp/,
  }) as HTMLAnchorElement;
  assert.ok(share.href.startsWith("https://wa.me/?text="));
  assert.ok(
    decodeURIComponent(share.href).includes(
      "https://signalstory.co.za/t/thabo",
    ),
  );
  assert.ok(body.getByText("Paying"));
  assert.ok(body.getByText("Paying since October"));
  assert.ok(body.getByText("Preview sent 6 December"));
  assert.ok(body.getByText("Offer sent 7 December"));
  assert.equal(linkUrl(vm.link), "https://signalstory.co.za/t/thabo");
  assert.equal(whatsappShareUrl("a b"), "https://wa.me/?text=a%20b");
});

test("Copy says Copied, stays Copied for 2 seconds, then goes back to Copy", async (t) => {
  const copied: string[] = [];
  t.mock.timers.enable({ apis: ["setTimeout"] });
  try {
    const { body, fireEvent, act } = await draw(MyLinkScreen, {
      vm,
      copy: (text) => {
        copied.push(text);
      },
    });
    fireEvent.click(body.getByRole("button", { name: "Copy" }));
    // The copy settles on a microtask; flush it inside act so the Copied state lands.
    await act(async () => {
      await Promise.resolve();
    });
    assert.deepEqual(copied, ["https://signalstory.co.za/t/thabo"]);
    assert.ok(body.getByRole("button", { name: "Copied" }));
    act(() => {
      t.mock.timers.tick(1999);
    });
    assert.ok(
      body.getByRole("button", { name: "Copied" }),
      "still Copied just before 2 seconds",
    );
    act(() => {
      t.mock.timers.tick(1);
    });
    assert.equal(body.queryByRole("button", { name: "Copied" }), null);
    assert.ok(
      body.getByRole("button", { name: "Copy" }),
      "back to Copy at 2 seconds",
    );
    assert.equal(COPIED_MS, 2000);
  } finally {
    t.mock.timers.reset();
  }
});

test("an injected Copied duration is the one the button reverts on", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  try {
    const { body, fireEvent, act } = await draw(MyLinkScreen, {
      vm,
      copiedMs: 500,
      copy: () => {},
    });
    fireEvent.click(body.getByRole("button", { name: "Copy" }));
    await act(async () => {
      await Promise.resolve();
    });
    assert.ok(body.getByRole("button", { name: "Copied" }));
    act(() => {
      t.mock.timers.tick(500);
    });
    assert.ok(
      body.getByRole("button", { name: "Copy" }),
      "reverted at the injected 500 ms, not at the 2 second default",
    );
  } finally {
    t.mock.timers.reset();
  }
});

test("a failed copy never says Copied", async () => {
  const { body, fireEvent } = await draw(MyLinkScreen, {
    vm,
    copy: () => Promise.reject(new Error("no clipboard")),
  });
  fireEvent.click(body.getByRole("button", { name: "Copy" }));
  await new Promise((resolve) => setTimeout(resolve, 50));
  assert.equal(body.queryByRole("button", { name: "Copied" }), null);
  assert.ok(body.getByRole("button", { name: "Copy" }));
});

test("Share reports its address to the wiring, and Add a business myself goes to the add page", async () => {
  const shared: string[] = [];
  const { paths, onNavigate } = recorder();
  const { body, fireEvent } = await draw(MyLinkScreen, {
    vm,
    onShare: (url) => shared.push(url),
    onNavigate,
  });
  fireEvent.click(body.getByRole("link", { name: /Share on WhatsApp/ }));
  assert.equal(shared.length, 1);
  assert.ok((shared[0] as string).startsWith("https://wa.me/?text="));
  fireEvent.click(body.getByRole("link", { name: "Add a business myself" }));
  assert.deepEqual(paths, ["/link/add"]);
});
