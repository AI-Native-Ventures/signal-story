import type { TeamMember } from "@/features/company-team/teamModels";

import type {
  CompanyFunctionHead,
  FunctionId,
  FunctionSlotView,
} from "./cofounderRecords";

export type { FunctionId } from "./cofounderRecords";

export const FUNCTION_ORDER: FunctionId[] = [
  "sales",
  "operations",
  "customer_success",
  "finance",
  "brand",
];

export const FUNCTION_DETAILS: Record<
  FunctionId,
  {
    name: string;
    subFunctions: string[];
    suggestedHire: string;
    hireRoleId?: string;
  }
> = {
  sales: {
    name: "Sales",
    subFunctions: [
      "Lead finding",
      "Outreach",
      "Follow-ups",
      "Calls",
      "Quotes",
      "Closing",
    ],
    suggestedHire: "Business development",
    hireRoleId: "built-in-role-business-development",
  },
  operations: {
    name: "Operations",
    subFunctions: [
      "Client intake",
      "Delivery",
      "Revisions",
      "Launch",
      "Handover",
    ],
    suggestedHire: "Covered by Scout until the playbook phase",
  },
  customer_success: {
    name: "Customer Success",
    subFunctions: ["Client chats", "Change requests", "Upsell", "Reviews"],
    suggestedHire: "Client Success Manager",
  },
  finance: {
    name: "Finance",
    subFunctions: [
      "Invoices",
      "Deposits",
      "Recurring plans",
      "Chasing payments",
      "Costs",
    ],
    suggestedHire: "Bookkeeper",
    hireRoleId: "built-in-role-bookkeeper",
  },
  brand: {
    name: "Brand",
    subFunctions: [
      "Website",
      "Portfolio",
      "Offer and prices",
      "Voice",
      "Marketing",
    ],
    suggestedHire: "Brand and Content Lead",
    hireRoleId: "built-in-role-writer",
  },
};

/**
 * The jobs the company map draws around a part. Only Sales has an arm: the
 * other four parts are people, not job lists, and clicking one opens the chat
 * with its head. `FUNCTION_DETAILS.subFunctions` stays the wider vocabulary
 * that Needs you uses to file an item under a job; the map reads this list.
 */
export const COMPANY_MAP_JOBS: Record<FunctionId, readonly string[]> = {
  sales: ["Lead finding", "Outreach"],
  operations: [],
  customer_success: [],
  finance: [],
  brand: [],
};

/** True only for a part that opens a list of jobs on the map. */
export function companyMapPartHasJobs(functionId: FunctionId): boolean {
  return COMPANY_MAP_JOBS[functionId].length > 0;
}

export const FUNCTION_DESCRIPTIONS: Record<FunctionId, string> = {
  sales:
    "Find small businesses that need a better website, start the conversation and close.",
  operations:
    "Deliver the work your company promises, from the first brief through launch.",
  customer_success:
    "Keep clients close, resolve changes and find the next useful step together.",
  finance: "Invoices, deposits, recurring plans and costs.",
  brand:
    "Keep your company's offer, voice and work clear wherever people find you.",
};

export function isFunctionId(value: string): value is FunctionId {
  return (FUNCTION_ORDER as string[]).includes(value);
}

function emptySlot(functionId: FunctionId): FunctionSlotView {
  return { functionId, state: "empty", leadPubkey: null };
}

/** Always returns the five canonical slots and clears leads absent from the active team. */
export function buildFunctionSlotViews(
  heads: readonly CompanyFunctionHead[],
  members: readonly TeamMember[],
): FunctionSlotView[] {
  const headByFunction = new Map(
    heads.map((head) => [head.functionId, head] as const),
  );
  const memberByPubkey = new Map(
    members.map((member) => [member.pubkey.toLowerCase(), member] as const),
  );

  return FUNCTION_ORDER.map((functionId) => {
    const head = headByFunction.get(functionId);
    if (head?.state !== "filled" || !head.leadPubkey) {
      return head?.state === "covered_by_scout"
        ? { functionId, state: "covered_by_scout", leadPubkey: null }
        : emptySlot(functionId);
    }
    const member = memberByPubkey.get(head.leadPubkey.toLowerCase());
    const status = member?.position?.head.status;
    if (!member || status === "terminated" || status === "paused") {
      return emptySlot(functionId);
    }
    return { functionId, state: "filled", leadPubkey: member.pubkey };
  });
}

/** Free-tier model ids end in `:free`; providers report no cost for them. */
export function isFreeWorkerModel(model: string): boolean {
  return model.trim().toLowerCase().endsWith(":free");
}
