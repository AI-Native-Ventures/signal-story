import assert from "node:assert/strict";
import test from "node:test";

import { COMPANY_MAP_JOBS, FUNCTION_ORDER } from "./functions.ts";
import {
  companyMapJobKey,
  companyMapJobNeedsCount,
  companyMapWhatsAppSearch,
  companyMapWindowJobForRoute,
  companyMapWindowSearch,
  getCompanyMapJobRoute,
  hasRouteForEveryCompanyMapJob,
  isCompanyMapWindowJob,
} from "./companyMapJobRoutes.ts";

test("every job the map draws has an explicit destination", () => {
  assert.equal(hasRouteForEveryCompanyMapJob(), true);
  for (const functionId of FUNCTION_ORDER) {
    for (const jobName of COMPANY_MAP_JOBS[functionId]) {
      assert.ok(
        getCompanyMapJobRoute(functionId, jobName),
        `${functionId}:${jobName} has a route table entry`,
      );
    }
  }
});

test("Sales has two jobs and they keep their real route targets", () => {
  assert.deepEqual(COMPANY_MAP_JOBS.sales, ["Lead finding", "Outreach"]);
  assert.deepEqual(getCompanyMapJobRoute("sales", "Lead finding"), {
    kind: "app",
    to: "/discovery",
  });
  assert.deepEqual(getCompanyMapJobRoute("sales", "Outreach"), {
    kind: "whatsapp",
    tab: "needs-you",
  });
});

test("removed jobs have no route, no search marker and are not window roots", () => {
  for (const [functionId, jobName] of [
    ["sales", "Calls"],
    ["sales", "Follow-ups"],
    ["sales", "Quotes"],
    ["sales", "Closing"],
    ["operations", "Delivery"],
    ["operations", "Revisions"],
    ["customer_success", "Client chats"],
    ["finance", "Invoices"],
    ["finance", "Costs"],
    ["brand", "Website"],
  ]) {
    assert.equal(getCompanyMapJobRoute(functionId, jobName), null);
    assert.equal(companyMapWindowSearch(functionId, jobName), undefined);
    assert.equal(
      isCompanyMapWindowJob({ functionId, jobName }),
      false,
      `${functionId}:${jobName} is not a map window root`,
    );
  }
});

test("every tab of the Outreach desk is the one Outreach job", () => {
  for (const whatsappDeskTab of [
    "needs-you",
    "chats",
    "pipeline",
    "discussion",
  ]) {
    assert.deepEqual(
      companyMapWindowJobForRoute("/channels/outreach", { whatsappDeskTab }),
      { functionId: "sales", jobName: "Outreach" },
      whatsappDeskTab,
    );
  }
  assert.deepEqual(companyMapWindowJobForRoute("/lists/a-list"), {
    functionId: "sales",
    jobName: "Outreach",
  });
  assert.deepEqual(companyMapWindowJobForRoute("/leads"), {
    functionId: "sales",
    jobName: "Outreach",
  });
  assert.deepEqual(companyMapWindowJobForRoute("/discovery"), {
    functionId: "sales",
    jobName: "Lead finding",
  });
});

test("an old bookmark naming a removed job falls back to what the route is", () => {
  // Closing and Follow-ups were jobs; their desk tabs are Outreach now.
  assert.deepEqual(
    companyMapWindowJobForRoute("/channels/outreach", {
      mapJob: "sales:Closing",
      whatsappDeskTab: "pipeline",
    }),
    { functionId: "sales", jobName: "Outreach" },
  );
  assert.deepEqual(
    companyMapWindowJobForRoute("/channels/outreach", {
      mapJob: "customer_success:Client chats",
      whatsappDeskTab: "chats",
    }),
    { functionId: "sales", jobName: "Outreach" },
  );
  // Customers is a plain page now, not a Sales job.
  assert.equal(companyMapWindowJobForRoute("/clients"), null);
  assert.equal(
    companyMapWindowJobForRoute("/clients", { mapJob: "sales:Quotes" }),
    null,
  );
  assert.equal(companyMapWindowJobForRoute("/clients/record/123"), null);
  for (const pathname of [
    "/money",
    "/money/invoices",
    "/work",
    "/company/access",
  ]) {
    assert.equal(companyMapWindowJobForRoute(pathname), null);
  }
});

test("a marked job on a route that is not its own opens nothing", () => {
  assert.equal(
    companyMapWindowJobForRoute("/discovery", { mapJob: "sales:Outreach" }),
    null,
  );
});

test("persisted trails from older builds are rejected, not revived", () => {
  assert.equal(
    isCompanyMapWindowJob({ functionId: "sales", jobName: "Outreach" }),
    true,
  );
  for (const stale of [
    { functionId: "sales", jobName: "Calls", noScreen: true },
    { functionId: "sales", jobName: "Closing" },
    { functionId: "finance", jobName: "Deposits" },
    {
      functionId: "operations",
      jobName: "Operations",
      kind: "workflow",
      playbookId: "3c2f6a0e-1b7d-4f0a-9c55-7a1d0e4b2f11",
      stepId: null,
      target: "operations",
    },
  ]) {
    assert.equal(isCompanyMapWindowJob(stale), false);
  }
});

test("a window search is only marked for a job the map still has", () => {
  assert.deepEqual(companyMapWindowSearch("sales", "Outreach"), {
    mapJob: companyMapJobKey("sales", "Outreach"),
  });
});

test("items filed under removed Sales jobs count under Outreach", () => {
  const byJob = {
    "sales:Outreach": 1,
    "sales:Follow-ups": 2,
    "sales:Calls": 1,
    "sales:Closing": 4,
    "sales:Lead finding": 5,
    "finance:Deposits": 7,
  };
  assert.equal(companyMapJobNeedsCount(byJob, "sales", "Outreach"), 8);
  assert.equal(companyMapJobNeedsCount(byJob, "sales", "Lead finding"), 5);
  assert.equal(companyMapJobNeedsCount({}, "sales", "Outreach"), 0);
});

test("WhatsApp map searches preserve a job trail through setup", () => {
  assert.deepEqual(
    companyMapWhatsAppSearch("sales:Outreach", "needs-you", "channel"),
    { mapJob: "sales:Outreach", whatsappDeskTab: "needs-you" },
  );
  assert.deepEqual(
    companyMapWhatsAppSearch("sales:Outreach", "needs-you", "setup"),
    { mapJob: "sales:Outreach", outreachDeskTab: "needs-you" },
  );
});
