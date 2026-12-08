import assert from "node:assert/strict";
import test from "node:test";

import { mapShellTrailForPath } from "./topBarBreadcrumbs.ts";

test("map shell omits the trail on both company-map home routes", () => {
  assert.equal(mapShellTrailForPath("/"), null);
  assert.equal(mapShellTrailForPath("/company/map"), null);
});

test("map shell maps screens to the company part and job from funcs.js", () => {
  assert.deepEqual(mapShellTrailForPath("/discovery"), {
    part: "Sales",
    job: "Lead finding",
  });
  assert.deepEqual(mapShellTrailForPath("/leads"), {
    part: "Sales",
    job: "Outreach",
  });
  assert.deepEqual(mapShellTrailForPath("/pipeline"), {
    part: "Sales",
    job: "Outreach",
  });
  assert.deepEqual(mapShellTrailForPath("/campaign"), {
    part: "Sales",
    job: "Lead finding",
  });
  assert.deepEqual(mapShellTrailForPath("/discovery/campaigns"), {
    part: "Sales",
    job: "Lead finding",
  });
  assert.deepEqual(mapShellTrailForPath("/lists/list-1"), {
    part: "Sales",
    job: "Outreach",
  });
  assert.deepEqual(mapShellTrailForPath("/clients"), { screen: "Customers" });
  assert.deepEqual(mapShellTrailForPath("/clients/client-1"), {
    screen: "Customer",
  });
  assert.deepEqual(mapShellTrailForPath("/clients/record/client-1"), {
    screen: "Customer record",
  });
  assert.deepEqual(mapShellTrailForPath("/messages/new"), {
    screen: "New message",
  });
  assert.deepEqual(
    mapShellTrailForPath("/channels/outreach-id", { channelName: "Outreach" }),
    { part: "Sales", job: "Outreach" },
  );
  // Brand has no jobs any more, so its channel is just a chat.
  assert.deepEqual(
    mapShellTrailForPath("/channels/marketing-id", {
      channelName: "Marketing",
    }),
    { screen: "Marketing" },
  );
});

test("map shell gives independent routes their own screen label", () => {
  assert.deepEqual(mapShellTrailForPath("/today/needs-you"), {
    screen: "Needs you",
  });
  assert.deepEqual(mapShellTrailForPath("/settings"), {
    screen: "Settings",
  });
  assert.deepEqual(mapShellTrailForPath("/channels/team-room"), {
    screen: "Chat",
  });
  assert.deepEqual(
    mapShellTrailForPath("/channels/team-room", { channelName: "Watercooler" }),
    { screen: "Watercooler" },
  );
});
