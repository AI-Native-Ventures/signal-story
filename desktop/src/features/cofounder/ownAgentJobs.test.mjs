import assert from "node:assert/strict";
import test from "node:test";

import {
  buildOwnCompanyAgent,
  companyJobAssigneeIsOnActiveTeam,
  newOwnAgentDraft,
  ownAgentJobsForMap,
  ownAgentDraftIsReady,
} from "./ownAgentJobs.ts";

test("an own-agent draft creates a company job and managed-agent persona input", () => {
  const draft = newOwnAgentDraft("operations");
  draft.name = "Designer";
  draft.description = "Creates website designs for client projects.";
  const agent = buildOwnCompanyAgent(draft, "Example Company", "Maya");

  assert.match(draft.jobId, /^[0-9a-f-]{36}$/i);
  assert.equal(ownAgentDraftIsReady(draft), true);
  assert.equal(agent.part, "operations");
  assert.equal(agent.job, "Designer");
  assert.equal(agent.does[0], draft.description);
  assert.equal(agent.companyName, "Example Company");
  assert.equal(agent.headName, "Maya");
});

test("own-agent drafts require a name of at most forty characters and a job", () => {
  const draft = newOwnAgentDraft("operations");
  draft.name = "Designer";
  assert.equal(ownAgentDraftIsReady(draft), false);
  draft.description = "Designs client websites.";
  assert.equal(ownAgentDraftIsReady(draft), true);
  draft.name = "D".repeat(41);
  assert.equal(ownAgentDraftIsReady(draft), false);
});

test("an own-job offshoot disappears through each company-agent removal path", () => {
  const pubkey = "a".repeat(64);
  const head = {
    functionId: "operations",
    jobId: "00000000-0000-4000-8000-000000000021",
    jobName: "Designer",
    state: "filled",
    assigneePubkey: pubkey,
  };
  const activeMember = { pubkey, position: { head: { status: "active" } } };
  assert.deepEqual(ownAgentJobsForMap([head], [activeMember]), [
    {
      assigneePubkey: pubkey,
      functionId: "operations",
      jobId: head.jobId,
      name: "Designer",
    },
  ]);

  for (const [path, remainingMembers] of [
    [
      "Remove from Team",
      [{ pubkey, position: { head: { status: "terminated" } } }],
    ],
    ["Remove member", []],
    ["Fire or delete agent", []],
  ]) {
    assert.equal(
      companyJobAssigneeIsOnActiveTeam(pubkey, remainingMembers),
      false,
      path,
    );
    assert.deepEqual(ownAgentJobsForMap([head], remainingMembers), [], path);
  }
});
