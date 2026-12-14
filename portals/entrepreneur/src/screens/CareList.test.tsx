// entrepreneur/CareList: her own clients open the client page, a client she only covers opens the chat, a waiting question
// shows its age and count, the money lines come from the server's cents, and the tabs report the tab picked.
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, installDom, recorder } from "../../tests/unit/dom.ts";
import { CareListScreen } from "./CareList.tsx";
import type { CareListVm } from "./CareList.vm.ts";

installDom();
const vm = fixture<CareListVm>("CareList");

test("a waiting question shows the text, its age and how many are waiting", async () => {
  const { body, show } = await draw(CareListScreen, { vm });
  assert.ok(body.getByText("Can I get a page for my second branch?"));
  assert.ok(body.getByText("3 hours"));
  assert.ok(body.getByText("1 question waiting"));
  assert.ok(body.getByText("No questions"));
  const waiting = vm.rows[0]?.waiting as NonNullable<
    CareListVm["rows"][number]["waiting"]
  >;
  show({
    vm: {
      ...vm,
      rows: [
        {
          ...vm.rows[0],
          waiting: { ...waiting, hoursAgo: 1, count: 3 },
        } as CareListVm["rows"][number],
      ],
    },
  });
  assert.ok(body.getByText("1 hour"));
  assert.ok(body.getByText("3 questions waiting"));
  assert.equal(
    body.queryByText("Royal Funeral Services"),
    null,
    "the old rows are gone",
  );
});

test("the cover line adds up from the server's cents and says 1 day in the singular", async () => {
  const { body, show } = await draw(CareListScreen, { vm });
  assert.ok(
    body.getByText(
      "R26.67 for each day you do work for them. 2 days so far: R53.34.",
    ),
  );
  const cover = vm.rows[1]?.cover as NonNullable<
    CareListVm["rows"][number]["cover"]
  >;
  show({
    vm: {
      ...vm,
      rows: [
        {
          ...(vm.rows[1] as CareListVm["rows"][number]),
          cover: { ...cover, daysSoFar: 1, soFarCents: 2667 },
        },
      ],
    },
  });
  assert.ok(
    body.getByText(
      "R26.67 for each day you do work for them. 1 day so far: R26.67.",
    ),
  );
});

test("her own client opens the client page and a covered client opens the chat", async () => {
  const { paths, onNavigate } = recorder();
  const { body, fireEvent } = await draw(CareListScreen, { vm, onNavigate });
  fireEvent.click(body.getByRole("link", { name: /Nomsa Beauty/ }));
  fireEvent.click(body.getByRole("link", { name: /Royal Funeral Services/ }));
  assert.deepEqual(paths, [
    "/clients/nomsa-beauty",
    "/chat/royal-funeral-services",
  ]);
});

test("the earnings and room rows follow the view model", async () => {
  const { body, show } = await draw(CareListScreen, { vm });
  assert.ok(body.getByText("You earn for Nomsa Beauty"));
  assert.ok(body.getByText("R200 a month"));
  assert.ok(body.getByText("4 more clients"));
  assert.ok(body.getByText("4 working hours"));
  show({ vm: { ...vm, earns: null, room: 1 } });
  assert.equal(body.queryByText(/^You earn for/), null);
  assert.ok(body.getByText("1 more client"));
});

test("the tabs report the tab picked", async () => {
  const picked: string[] = [];
  const { body, fireEvent } = await draw(CareListScreen, {
    vm,
    onTab: (tab) => picked.push(tab),
  });
  fireEvent.click(body.getByRole("radio", { name: /I earn from 10/ }));
  assert.deepEqual(picked, ["earn"]);
});
