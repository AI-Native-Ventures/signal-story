import { useMemo } from "react";

import { useMyRelayMembershipQuery } from "@/features/community-members/hooks";
import { useNeedsMeQuery } from "@/features/home/needsMeHooks";
import {
  useWhatsAppBatchesQuery,
  useWhatsAppContactsQuery,
  useWhatsAppDraftsQuery,
  useWhatsAppPendingBatchDetailsQuery,
  useWhatsAppStatusQuery,
} from "@/features/whatsapp-outreach/whatsappOutreachQueries";
import { useCommunities } from "@/features/communities/useCommunities";
import { useIdentityQuery } from "@/shared/api/hooks";

import { useCofounderSettingsQuery } from "./hooks";
import { buildNeedsYou } from "./needsYou";
import { useNumbersQuery } from "./numbersHooks";
import { usePlansQuery } from "./planHooks";
import { usePlaybooksQuery } from "./playbookHooks";
import { isFirstLoad } from "./queryStatus";

/**
 * The Needs you list for Today. Asks and the WhatsApp outreach queue show as
 * they always did; plans show only while co-founder mode is on, because the
 * relay refuses to approve a proposal while it is off.
 */
export function useNeedsYouQuery() {
  const { activeCommunity } = useCommunities();
  const myPubkey = useIdentityQuery().data?.pubkey?.toLowerCase() ?? null;
  const needsMe = useNeedsMeQuery();
  const membership = useMyRelayMembershipQuery();
  const role = membership.data?.role;
  const canApprove = role === "owner" || role === "admin";
  const cofounder = useCofounderSettingsQuery(activeCommunity?.id ?? null);
  const cofounderOn = cofounder.data?.settings.enabled === true;
  const plans = usePlansQuery(cofounder.data?.exists === true);
  const playbooks = usePlaybooksQuery(cofounder.data?.exists === true);
  const numbers = useNumbersQuery(cofounderOn && canApprove);
  const whatsappStatus = useWhatsAppStatusQuery(canApprove);
  const outreachConnected = whatsappStatus.data?.connected === true;
  const batches = useWhatsAppBatchesQuery(
    "pending",
    canApprove && outreachConnected,
  );
  const batchDetails = useWhatsAppPendingBatchDetailsQuery(
    canApprove && outreachConnected,
  );
  const drafts = useWhatsAppDraftsQuery(canApprove && outreachConnected);
  const contacts = useWhatsAppContactsQuery(canApprove && outreachConnected);

  const model = useMemo(
    () =>
      buildNeedsYou({
        canApprove,
        asks: needsMe.data.asks,
        plans: (plans.data ?? []).filter(
          (plan) => cofounderOn || plan.status !== "proposed",
        ),
        // A proposal waits only while the mode is on; steps of running copies show either way.
        playbooks: (playbooks.data?.playbooks ?? []).filter(
          (playbook) => cofounderOn || playbook.pending === null,
        ),
        playbookJobs: playbooks.data?.jobs ?? [],
        whatsappBatches: batches.data ?? [],
        whatsappBatchDetails: batchDetails.data ?? [],
        whatsappDrafts: drafts.data ?? [],
        goals: cofounderOn ? (numbers.data?.goals ?? []) : [],
        reviews: cofounderOn ? (numbers.data?.reviews ?? []) : [],
      }),
    [
      canApprove,
      cofounderOn,
      needsMe.data.asks,
      plans.data,
      playbooks.data,
      batches.data,
      batchDetails.data,
      drafts.data,
      numbers.data,
    ],
  );

  const whatsappError = canApprove
    ? (whatsappStatus.error ??
      (outreachConnected
        ? (batches.error ??
          batchDetails.error ??
          drafts.error ??
          contacts.error)
        : null))
    : null;
  const whatsappPending =
    canApprove &&
    Boolean(activeCommunity?.relayUrl) &&
    (whatsappStatus.isPending ||
      (outreachConnected &&
        (batches.isPending ||
          batchDetails.isPending ||
          drafts.isPending ||
          contacts.isPending)));

  return {
    model,
    livePlaybooks: playbooks.data?.playbooks ?? [],
    livePlaybookJobs: playbooks.data?.jobs ?? [],
    liveGoals: cofounderOn ? (numbers.data?.goals ?? []) : [],
    liveReviews: cofounderOn ? (numbers.data?.reviews ?? []) : [],
    whatsappOutreachChannelId: whatsappStatus.data?.outreachChannelId ?? null,
    whatsappBatchDetails: batchDetails.data ?? [],
    whatsappContacts: contacts.data ?? [],
    myPubkey,
    whatsappDrafts: drafts.data ?? [],
    whatsappSummaryIsPending: whatsappPending,
    isPending:
      needsMe.isPending || isFirstLoad(plans) || isFirstLoad(playbooks),
    error: needsMe.asksError ?? plans.error ?? playbooks.error ?? null,
    summaryError:
      needsMe.asksError ??
      membership.error ??
      cofounder.error ??
      (cofounder.data?.exists === true
        ? (plans.error ?? playbooks.error)
        : null) ??
      (cofounderOn && canApprove ? numbers.error : null) ??
      null,
    whatsappError,
    refetch: () =>
      Promise.all([needsMe.refetch(), plans.refetch(), playbooks.refetch()]),
  };
}
