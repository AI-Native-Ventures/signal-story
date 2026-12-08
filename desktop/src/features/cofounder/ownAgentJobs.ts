import type { FunctionId } from "./cofounderRecords";
import type { PrebuiltAgent } from "./prebuiltAgents";
import type { CompanyJobHead } from "./jobAssignments";
import type { TeamMember } from "@/features/company-team/teamModels";

export type OwnAgentDraft = {
  description: string;
  functionId: FunctionId;
  jobId: string;
  name: string;
};

export type OwnAgentMapJob = {
  assigneePubkey: string;
  functionId: FunctionId;
  jobId: string;
  name: string;
};

export function companyJobAssigneeIsOnActiveTeam(
  pubkey: string,
  members: readonly TeamMember[],
): boolean {
  const normalized = pubkey.toLowerCase();
  return members.some(
    (member) =>
      member.pubkey.toLowerCase() === normalized &&
      member.position?.head.status !== "terminated",
  );
}

/** Show a custom job only while its assigned employee remains on the active company team. */
export function ownAgentJobsForMap(
  heads: readonly CompanyJobHead[],
  members: readonly TeamMember[],
): OwnAgentMapJob[] {
  return heads.flatMap((head) =>
    head.state === "filled" &&
    head.jobName &&
    head.assigneePubkey &&
    companyJobAssigneeIsOnActiveTeam(head.assigneePubkey, members)
      ? [
          {
            assigneePubkey: head.assigneePubkey,
            functionId: head.functionId,
            jobId: head.jobId,
            name: head.jobName,
          },
        ]
      : [],
  );
}

export function newOwnAgentDraft(functionId: FunctionId): OwnAgentDraft {
  return {
    description: "",
    functionId,
    jobId: globalThis.crypto.randomUUID(),
    name: "",
  };
}

export function ownAgentDraftIsReady(draft: OwnAgentDraft): boolean {
  return (
    draft.name.trim().length > 0 &&
    [...draft.name.trim()].length <= 40 &&
    draft.description.trim().length > 0
  );
}

export function buildOwnCompanyAgent(
  draft: OwnAgentDraft,
  companyName: string,
  headName: string,
): PrebuiltAgent {
  const name = draft.name.trim() || "Your own agent";
  const description = draft.description.trim() || "Describe this agent's job.";
  return {
    id: `own-agent-${draft.jobId}`,
    part: draft.functionId,
    job: name,
    name,
    does: [description],
    asks: ["The owner's approval before any new message leaves the company."],
    firstMove:
      "Ask the owner what is most useful to do first, then start that work.",
    firstMessage:
      "I am ready to get started. What should I take care of first?",
    available: true,
    unavailableReason: "",
    companyName: companyName.trim() || "Company",
    headName,
  };
}
