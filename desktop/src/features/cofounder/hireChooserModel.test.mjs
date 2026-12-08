import assert from "node:assert/strict";
import test from "node:test";

import { hireChooserStepForSlot } from "./hireChooserModel.ts";

test("the company hire chooser opens heads until a department already has one", () => {
  assert.equal(hireChooserStepForSlot(undefined), "head");
  assert.equal(
    hireChooserStepForSlot({
      functionId: "operations",
      state: "empty",
      leadPubkey: null,
    }),
    "head",
  );
  assert.equal(
    hireChooserStepForSlot({
      functionId: "operations",
      state: "covered_by_scout",
      leadPubkey: null,
    }),
    "head",
  );
  assert.equal(
    hireChooserStepForSlot({
      functionId: "operations",
      state: "filled",
      leadPubkey: "a".repeat(64),
    }),
    "jobs",
  );
});
