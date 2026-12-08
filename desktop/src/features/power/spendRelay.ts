import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useCommunities } from "@/features/communities/useCommunities";
import { getRelaySelf } from "@/features/moderation/lib/relaySelf";
import { relayClient } from "@/shared/api/relayClient";
import { signRelayEvent } from "@/shared/api/tauri";
import {
  KIND_AI_SPEND_RECORD_ACTION,
  KIND_EMPLOYEE_AI_ALLOWANCE_ACTION,
  KIND_EMPLOYEE_AI_ALLOWANCE_HEAD,
} from "@/shared/constants/kinds";

import {
  allowanceActionTags,
  COMPANY_SPEND_HEAD_QUERY_LIMIT,
  parseEmployeeAllowanceHeadEvent,
  spendActionTags,
  type AiSpendRecordAction,
  type EmployeeAllowanceAction,
  type EmployeeAllowanceHeadRecord,
} from "./spendModels";
export const employeeAllowanceHeadsQueryKey = (relayUrl: string | null) =>
  ["employee-ai-allowances", relayUrl] as const;
export const aiSpendHeadsQueryKey = (relayUrl: string | null) =>
  ["ai-spend-records", relayUrl] as const;

async function fetchEmployeeAllowanceHeads(): Promise<{
  relaySelf: string;
  records: EmployeeAllowanceHeadRecord[];
}> {
  const relaySelf = await getRelaySelf();
  if (!relaySelf)
    throw new Error("This relay does not advertise a signing identity.");
  const events = await relayClient.fetchEvents({
    kinds: [KIND_EMPLOYEE_AI_ALLOWANCE_HEAD],
    authors: [relaySelf],
    limit: COMPANY_SPEND_HEAD_QUERY_LIMIT,
  });
  if (events.length >= COMPANY_SPEND_HEAD_QUERY_LIMIT) {
    throw new Error(
      "The employee allowance list exceeds the supported read limit.",
    );
  }
  return {
    relaySelf,
    records: events.map((event) => {
      const parsed = parseEmployeeAllowanceHeadEvent(event, relaySelf);
      if (!parsed)
        throw new Error("The relay returned an invalid employee allowance.");
      return parsed;
    }),
  };
}
export function useEmployeeAllowanceHeadsQuery(enabled = true) {
  const { activeCommunity } = useCommunities();
  const relayUrl = activeCommunity?.relayUrl ?? null;
  return useQuery({
    enabled: enabled && relayUrl !== null,
    queryKey: employeeAllowanceHeadsQueryKey(relayUrl),
    queryFn: fetchEmployeeAllowanceHeads,
    staleTime: 15_000,
    refetchOnWindowFocus: true,
  });
}
export function useEmployeeAllowanceMutation() {
  const queryClient = useQueryClient();
  const { activeCommunity } = useCommunities();
  const relayUrl = activeCommunity?.relayUrl ?? null;
  return useMutation({
    mutationFn: async (action: EmployeeAllowanceAction) => {
      const event = await signRelayEvent({
        kind: KIND_EMPLOYEE_AI_ALLOWANCE_ACTION,
        content: JSON.stringify(action),
        tags: allowanceActionTags(action),
      });
      await relayClient.publishEvent(
        event,
        "Timed out saving the employee allowance.",
        "Failed to save the employee allowance.",
      );
      return event;
    },
    onSettled: () =>
      queryClient.invalidateQueries({
        queryKey: employeeAllowanceHeadsQueryKey(relayUrl),
      }),
  });
}

export function useAiSpendRecordMutation() {
  const queryClient = useQueryClient();
  const { activeCommunity } = useCommunities();
  const relayUrl = activeCommunity?.relayUrl ?? null;
  return useMutation({
    mutationFn: async (action: AiSpendRecordAction) => {
      const event = await signRelayEvent({
        kind: KIND_AI_SPEND_RECORD_ACTION,
        content: JSON.stringify(action),
        tags: spendActionTags(action),
      });
      await relayClient.publishEvent(
        event,
        "Timed out saving the AI spend record.",
        "Failed to save the AI spend record.",
      );
      return event;
    },
    onSettled: () =>
      queryClient.invalidateQueries({
        queryKey: aiSpendHeadsQueryKey(relayUrl),
      }),
  });
}
