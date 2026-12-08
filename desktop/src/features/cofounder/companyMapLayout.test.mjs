import assert from "node:assert/strict";
import test from "node:test";

import { COMPANY_MAP_JOBS, FUNCTION_ORDER } from "./functions.ts";
import {
  COMPANY_MAP_CENTER,
  COMPANY_MAP_LAYOUT,
  COMPANY_MAP_SIZE,
  buildCompanyMapLayout,
} from "./companyMapLayout.ts";

test("the layout includes every part and only the jobs the map draws, once", () => {
  const layout = buildCompanyMapLayout();
  assert.deepEqual(
    layout.parts.map((part) => part.functionId),
    FUNCTION_ORDER,
  );
  assert.deepEqual(
    layout.jobs.map((job) => `${job.functionId}:${job.name}`).sort(),
    FUNCTION_ORDER.flatMap((functionId) =>
      COMPANY_MAP_JOBS[functionId].map((name) => `${functionId}:${name}`),
    ).sort(),
  );
  assert.equal(
    new Set(layout.jobs.map((job) => `${job.functionId}:${job.name}`)).size,
    layout.jobs.length,
  );
});

test("the company hub and arm distances match the board measurements", () => {
  assert.deepEqual(COMPANY_MAP_CENTER, { x: 700, y: 395 });
  assert.deepEqual(COMPANY_MAP_SIZE, { width: 1400, height: 790 });
  assert.deepEqual(
    Object.fromEntries(
      COMPANY_MAP_LAYOUT.parts.map(({ functionId, point }) => [
        functionId,
        point.x,
      ]),
    ),
    {
      sales: 980,
      operations: 420,
      customer_success: 420,
      finance: 980,
      brand: 420,
    },
  );
  assert.equal(COMPANY_MAP_LAYOUT.jobs[0]?.point.x, 1180);
  assert.equal(COMPANY_MAP_LAYOUT.jobs[1]?.point.x, 1180);
  assert.equal(
    COMPANY_MAP_LAYOUT.jobs.every((job) => job.point.x === 1180),
    true,
  );
});

test("only Sales has jobs, so no other part gets a job position", () => {
  const jobParts = new Set(
    COMPANY_MAP_LAYOUT.jobs.map((job) => job.functionId),
  );
  assert.deepEqual([...jobParts], ["sales"]);
  assert.equal(COMPANY_MAP_LAYOUT.jobs.length, 2);
  assert.equal(
    COMPANY_MAP_LAYOUT.jobs.some((job) =>
      ["Calls", "Follow-ups", "Quotes", "Closing"].includes(job.name),
    ),
    false,
  );
});

test("every part keeps the position it had on the approved board", () => {
  assert.deepEqual(
    Object.fromEntries(
      COMPANY_MAP_LAYOUT.parts.map(({ functionId, point }) => [
        functionId,
        point.y,
      ]),
    ),
    {
      sales: 239,
      operations: 151,
      customer_success: 387,
      finance: 562,
      brand: 623,
    },
  );
});

test("the two Sales jobs are centred on the Sales part, one row apart", () => {
  assert.deepEqual(
    COMPANY_MAP_LAYOUT.jobs.map((job) => [job.name, job.point.y]),
    [
      ["Lead finding", 212],
      ["Outreach", 266],
    ],
  );
});
