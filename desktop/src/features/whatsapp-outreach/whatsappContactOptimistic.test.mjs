import assert from "node:assert/strict";
import test from "node:test";

import {
  applyContactUpdate,
  moveStageCount,
  replaceContact,
} from "./whatsappContactOptimistic.ts";
import { contactLoad } from "./whatsappOutreachApi.ts";
import { parseWhatsAppContact } from "./whatsappOutreachModels.ts";
import {
  buildCustomerRecordIndex,
  createOutreachIdentityResolver,
  customerRecordForContact,
  customerRecordFromIndex,
  resolveOutreachContactIdentity,
} from "./outreachDeskUtils.ts";

const ME = "ef".repeat(32);
const AGENT = "ab".repeat(32);
const NOW = {
  selfPubkey: ME,
  nowIso: "2026-11-30T12:00:00.000Z",
  nowSeconds: 1_795_000_000,
};

function contact(overrides = {}) {
  return parseWhatsAppContact({
    waId: "27821237135",
    e164: "+27821237135",
    displayName: "Plane Tree Guesthouse",
    leadId: null,
    ownerPubkey: null,
    threadRootEventId: null,
    lastInboundAt: null,
    windowOpen: false,
    windowClosesAt: null,
    optedOut: false,
    paused: false,
    pauseReason: null,
    unanswered: false,
    stage: "contacted",
    ...overrides,
  });
}

test("a stage change shows at once and leaves the old contact untouched", () => {
  // GUARD: `applyContactUpdate`. The Pipeline draws a dropped card from it before the relay
  // answers; without it the card would wait for the relay and for the list to load again.
  const before = contact();
  const after = applyContactUpdate(before, { stage: "replied" }, NOW);
  assert.equal(after.stage, "replied");
  assert.equal(after.stageSetBy, ME);
  assert.equal(after.stageChangedAt, NOW.nowIso);
  assert.equal(
    before.stage,
    "contacted",
    "the contact it came from is not changed",
  );
  assert.notEqual(after, before);
  // A stage this app does not know is ignored, never shown.
  assert.equal(
    applyContactUpdate(before, { stage: "made_up" }, NOW).stage,
    "contacted",
  );
});

test("a new design brief replaces the old run, and approving starts the hosting", () => {
  const failed = contact({
    stage: "approved_for_design",
    designBrief: {
      designer: AGENT,
      failedReason: "Design was not available",
      canvasUrl: "https://claude.ai/artifact/old",
      attempts: 2,
    },
  });
  const retried = applyContactUpdate(
    failed,
    {
      stage: "approved_for_design",
      designBrief: {
        note: "No site.",
        links: ["https://facebook.com/acme"],
        designer: AGENT,
      },
    },
    NOW,
  );
  assert.equal(retried.designBrief.failedReason, null);
  assert.equal(retried.designBrief.canvasUrl, null);
  assert.equal(retried.designBrief.attempts, 0);
  assert.equal(retried.designBrief.requestedAt, NOW.nowSeconds);
  assert.deepEqual(retried.designBrief.links, ["https://facebook.com/acme"]);

  const ready = contact({
    stage: "design_ready",
    designBrief: {
      designer: AGENT,
      canvasUrl: "https://claude.ai/artifact/abc",
      hostFailedReason: "Site name is taken",
    },
  });
  const approved = applyContactUpdate(ready, { designApprove: true }, NOW);
  assert.equal(approved.designBrief.approvedAt, NOW.nowSeconds);
  assert.equal(approved.designBrief.approvedBy, ME);
  assert.equal(approved.designBrief.hostFailedReason, null);
  // Approving a lead with no brief changes nothing.
  assert.equal(
    applyContactUpdate(contact(), { designApprove: true }, NOW).designBrief,
    null,
  );
});

test("a call brief change keeps the fields it does not name", () => {
  const stored = contact({
    stage: "ready_to_call",
    callBrief: {
      link: "https://preview.example/a",
      note: "Quote ready.",
      assigneePubkey: AGENT,
    },
  });
  const changed = applyContactUpdate(
    stored,
    { callBrief: { assignee: ME } },
    NOW,
  );
  assert.equal(changed.callBrief.assigneePubkey, ME);
  assert.equal(changed.callBrief.link, "https://preview.example/a");
  assert.equal(changed.callBrief.note, "Quote ready.");
  const cleared = applyContactUpdate(
    stored,
    { callBrief: { note: null } },
    NOW,
  );
  assert.equal(cleared.callBrief.note, null);
});

test("changing one contact keeps every other contact object and the truncation flag", () => {
  const a = contact({ waId: "27820000001", e164: "+27820000001" });
  const b = contact({ waId: "27820000002", e164: "+27820000002" });
  const c = contact({ waId: "27820000003", e164: "+27820000003" });
  const list = contactLoad([a, b, c], true);
  const next = replaceContact(list, b.waId, (found) =>
    applyContactUpdate(found, { stage: "replied" }, NOW),
  );
  assert.equal(next.length, 3);
  assert.equal(next[0], a);
  assert.equal(next[2], c);
  assert.equal(next[1].stage, "replied");
  assert.equal(next.truncated, true);
  assert.equal(list[1], b, "the list it came from is not changed");
  assert.equal(
    replaceContact(list, "missing", (x) => x),
    list,
  );
  // Putting the original back (a refused move) restores that contact only.
  const reverted = replaceContact(next, b.waId, () => b);
  assert.equal(reverted[1], b);
  assert.equal(reverted[0], a);
});

test("the column totals follow a move without going below zero", () => {
  const counts = {
    stageCounts: { contacted: 1, replied: 4 },
    failedNotContacted: 0,
    totalContacts: 5,
    countsTruncated: false,
  };
  assert.deepEqual(moveStageCount(counts, "contacted", "replied").stageCounts, {
    contacted: 0,
    replied: 5,
  });
  assert.deepEqual(moveStageCount(counts, "none", "wants_call").stageCounts, {
    contacted: 1,
    replied: 4,
    wants_call: 1,
  });
  assert.equal(moveStageCount(counts, "replied", "replied"), counts);
  assert.equal(moveStageCount(null, "contacted", "replied"), null);
});

function records(count) {
  return {
    prospects: Array.from({ length: count }, (_, i) => ({
      record: {
        prospectId: `lead-${i % 40}`,
        prospect: {
          website: `https://site${i}.example`,
          location: "Johannesburg",
          contactName: `Person ${i}`,
          logoUrl: null,
          placePhotoUrl: null,
          party: { displayName: `Business ${i}`, partyId: `party-${i}` },
        },
      },
    })),
  };
}

test("the identity of a contact is the same answer as a search, from an index", () => {
  // GUARD: `prospectIndex`. The index must pick the FIRST prospect of an id, as `find` did, or
  // a business changes name when the list gets long.
  const book = records(200);
  for (const leadId of ["lead-0", "lead-7", "lead-39", "lead-missing", null]) {
    const c = contact({ leadId, businessName: "Fallback" });
    const expected = (() => {
      const lead = leadId
        ? book.prospects.find(({ record }) => record.prospectId === leadId)
            ?.record.prospect
        : undefined;
      return lead?.party.displayName ?? null;
    })();
    const identity = resolveOutreachContactIdentity(c, book);
    if (expected) assert.equal(identity.businessName, expected, String(leadId));
    else assert.equal(identity.isLinked, leadId === "lead-missing");
  }
  assert.equal(
    resolveOutreachContactIdentity(contact({ leadId: "lead-0" }), book)
      .businessName,
    "Business 0",
  );
});

test("an untouched contact keeps its identity, a changed one and new records redo it", () => {
  const book = records(10);
  const identityOf = createOutreachIdentityResolver();
  const a = contact({ leadId: "lead-1" });
  const first = identityOf(a, book);
  assert.equal(
    identityOf(a, book),
    first,
    "same contact, same records: not redone",
  );
  const moved = applyContactUpdate(a, { stage: "replied" }, NOW);
  assert.notEqual(
    identityOf(moved, book),
    first,
    "a changed contact is resolved again",
  );
  assert.notEqual(
    identityOf(a, records(10)),
    first,
    "new records are resolved again",
  );
});

test("customer records are found by party first, then lead, the first one winning", () => {
  const list = [
    { partyId: "p1", leadId: "lead-a", timeline: [] },
    { partyId: "p2", leadId: "lead-a", timeline: [] },
    { partyId: "p3", leadId: null, timeline: [] },
  ];
  const index = buildCustomerRecordIndex(list);
  for (const [partyId, leadId] of [
    ["p3", "lead-a"],
    [null, "lead-a"],
    ["p2", null],
    [null, null],
    ["nope", "nope"],
  ]) {
    const c = contact({ leadId });
    const identity = { partyId };
    assert.equal(
      customerRecordFromIndex(c, identity, index),
      customerRecordForContact(c, identity, list),
      `${partyId} ${leadId}`,
    );
  }
});
