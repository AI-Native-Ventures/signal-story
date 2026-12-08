import assert from "node:assert/strict";
import test from "node:test";

import {
  COMPANY_MAP_JOBS,
  companyMapPartHasJobs,
  FUNCTION_DETAILS,
  FUNCTION_ORDER,
} from "./functions.ts";

test("each company job has one current ownership location", () => {
  assert.equal(FUNCTION_DETAILS.finance.subFunctions.includes("Quotes"), false);
  assert.equal(
    FUNCTION_DETAILS.customer_success.subFunctions.includes("Renewals"),
    false,
  );
  assert.equal(FUNCTION_DETAILS.sales.subFunctions.includes("Quotes"), true);
});

test("the map keeps all five parts but only Sales has jobs", () => {
  assert.deepEqual(FUNCTION_ORDER, [
    "sales",
    "operations",
    "customer_success",
    "finance",
    "brand",
  ]);
  // Follow-ups, Calls, Quotes and Closing repeat the Outreach desk or point at
  // cut pages, so Sales keeps two jobs.
  assert.deepEqual(COMPANY_MAP_JOBS.sales, ["Lead finding", "Outreach"]);
  for (const gone of ["Follow-ups", "Calls", "Quotes", "Closing"]) {
    assert.equal(COMPANY_MAP_JOBS.sales.includes(gone), false);
  }
  for (const functionId of FUNCTION_ORDER.filter((id) => id !== "sales")) {
    assert.deepEqual(COMPANY_MAP_JOBS[functionId], []);
    assert.equal(companyMapPartHasJobs(functionId), false);
  }
  assert.equal(companyMapPartHasJobs("sales"), true);
});
