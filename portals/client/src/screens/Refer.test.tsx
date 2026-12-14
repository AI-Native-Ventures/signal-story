// client/Refer behaviour: the link and the friends come from the view model, Copy and Share send the link, a friend's status
// reads as drawn, and the footer total follows the view model. The pixels and copy: test:screens (client/Refer).
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, setupDom } from "../../tests/unit/screen-dom.ts";
import type { ReferVm } from "./Refer.vm.ts";

const vm = fixture<ReferVm>("Refer");
setupDom();

async function open(props: Record<string, unknown> = {}, v: ReferVm = vm) {
  const { ReferScreen } = await import("./Refer.tsx");
  const view = await draw(ReferScreen, { vm: v, ...props });
  return {
    ...view,
    show: (next: ReferVm) => view.show({ vm: next, ...props } as never),
  };
}

const friends = () =>
  [...document.querySelectorAll("main ul li")].map((li) => li.textContent);

test("refer: the link, both actions, the three friends and the footer as drawn", async () => {
  const { body } = await open();
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Tell a friend",
  );
  assert.ok(body.getByText("signalstory.co.za/r/kasicoals"));
  assert.ok(body.getByRole("button", { name: "Copy" }));
  assert.ok(body.getByRole("button", { name: "Share on WhatsApp" }));
  assert.deepEqual(friends(), [
    "Mama Thandi's KitchenYou earned R150",
    "Sbu's Car WashPreview ready",
    "Zodwa Hair StudioOpened your link",
  ]);
  assert.ok(
    body.getByText(
      "You have earned R150 so far. It comes off your next payment. Anything extra carries over to the month after.",
    ),
  );
});

test("Copy and Share send the link on the screen", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await open({
    onCopy: (link: string) => seen.push(`copy ${link}`),
    onShare: (link: string) => seen.push(`share ${link}`),
  });
  fireEvent.click(body.getByRole("button", { name: "Copy" }));
  fireEvent.click(body.getByRole("button", { name: "Share on WhatsApp" }));
  assert.deepEqual(seen, [
    "copy signalstory.co.za/r/kasicoals",
    "share signalstory.co.za/r/kasicoals",
  ]);
});

test("the link, the friends and the earnings follow a new view model", async () => {
  const { body, show } = await open();
  show({
    ...vm,
    link: "signalstory.co.za/r/other",
    friends: [
      {
        id: "gogo",
        name: "Gogo's Spaza",
        status: "earned",
        earnedCents: 22550,
      },
    ],
    earnedCents: 22550,
    copied: true,
  });
  assert.ok(body.getByText("signalstory.co.za/r/other"));
  assert.deepEqual(friends(), ["Gogo's SpazaYou earned R225.50"]);
  assert.ok(body.getByText(/You have earned R225.50 so far/));
  assert.ok(body.getByRole("button", { name: "Copied" }));
});

test("no friends yet says so instead of drawing an empty list", async () => {
  const { body } = await open({}, { ...vm, friends: [], earnedCents: 0 });
  assert.ok(body.getByText("Nobody yet. Share your link to start."));
  assert.equal(friends().length, 0);
});

test("two friends with the same business name both draw, with no duplicate key warning", async () => {
  const errors: string[] = [];
  const original = console.error;
  console.error = (...args: unknown[]) => {
    errors.push(args.map(String).join(" "));
  };
  try {
    await open(
      {},
      {
        ...vm,
        friends: [
          {
            id: "twin-1",
            name: "Twin Spaza",
            status: "earned",
            earnedCents: 15000,
          },
          {
            id: "twin-2",
            name: "Twin Spaza",
            status: "opened",
            earnedCents: 0,
          },
        ],
      },
    );
    assert.deepEqual(friends(), [
      "Twin SpazaYou earned R150",
      "Twin SpazaOpened your link",
    ]);
  } finally {
    console.error = original;
  }
  assert.ok(
    !errors.some((e) => e.includes("same key")),
    `duplicate key warning: ${errors.join(" | ")}`,
  );
});

test("only an earned friend is green; the others are grey", async () => {
  await open();
  const badges = [...document.querySelectorAll("main ul li .ss-badge")].map(
    (b) => b.getAttribute("data-tone"),
  );
  assert.deepEqual(badges, ["success", "neutral", "neutral"]);
});
