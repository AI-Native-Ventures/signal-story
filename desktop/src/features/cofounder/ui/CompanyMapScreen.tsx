import { useNavigate, useSearch } from "@tanstack/react-router";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  useAvailableAcpRuntimes,
  useManagedAgentsQuery,
} from "@/features/agents/hooks";
import { useAgentDialogDefaults } from "@/features/agents/ui/useAgentDialogDefaults";
import { WorkerModelDiscoveryWarmup } from "@/features/company-hiring/ui/hireConfigureModels";
import { useCompanyTeamQuery } from "@/features/company-team/teamRelay";
import { useChannelsQuery } from "@/features/channels/hooks";
import { TeamPage, TeamPageTitle } from "@/features/company-team/ui/TeamPage";
import { useCommunities } from "@/features/communities/useCommunities";
import { useMapShellEnabled } from "@/features/map-shell/useMapShellEnabled";
import { useIdentityQuery } from "@/shared/api/hooks";
import { fetchCurrentCompanyHireHead } from "@/features/company-hiring/hireRelay";
import { useProfileQuery, useUsersBatchQuery } from "@/features/profile/hooks";
import { useMyRelayMembershipQuery } from "@/features/community-members/hooks";
import { useCompanyJobHeadsQuery } from "../jobAssignments";
import type { PrebuiltAgent } from "../prebuiltAgents";
import { buildOwnCompanyAgent, newOwnAgentDraft } from "../ownAgentJobs";
import type { OwnAgentDraft } from "../ownAgentJobs";
import {
  useCofounderSettingsQuery,
  useFunctionSlotsQuery,
  useWorkerRunsQuery,
} from "../hooks";
import { useCompanyAccessQuery } from "../accessHooks";
import { workerEffectiveStatus } from "../cofounderRecords";
import { FUNCTION_ORDER } from "../functions";
import { useNeedsYouSummary } from "../needsYouSummary";
import { useWhatsAppStatusQuery } from "@/features/whatsapp-outreach/whatsappOutreachQueries";
import {
  companyMapScoutChannelId,
  companyMapScoutPubkey,
} from "../companyMapScout";
import {
  readPrebuiltHireCompletion,
  readPrebuiltHireStartup,
  type PrebuiltHireCompletion,
  type PrebuiltHireStartup,
} from "../prebuiltHireStorage";
import { findRecoverablePrebuiltHire } from "../prebuiltHireRecovery";
import { startPrebuiltHireAgent } from "../prebuiltHireStartup";

import { CompanyMapBoard } from "./companyMap/CompanyMapBoard";
import { HireHeadChooserDialog } from "./HireHeadChooserDialog";
import { PrebuiltHeadHireDialog } from "./PrebuiltHeadHireDialog";
import { useCompanyMapHeadChat } from "./companyMap/useCompanyMapHeadChat";
import type { CompanyMapWindowJob } from "../companyMapJobRoutes";

export function CompanyMapScreen({
  mapWindowJob = null,
  mapWindowDepth = 0,
  onMapWindowClose,
  onMapWindowFit,
}: {
  mapWindowJob?: CompanyMapWindowJob | null;
  mapWindowDepth?: number;
  onMapWindowClose?: () => void;
  onMapWindowFit?: () => void;
} = {}) {
  const { activeCommunity } = useCommunities();
  const communityId = activeCommunity?.id ?? null;
  const relayUrl = activeCommunity?.relayUrl ?? null;
  const activeCommunityIdRef = useRef<string | null>(communityId);
  activeCommunityIdRef.current = communityId;
  const shouldWarmModelDiscovery = Boolean(activeCommunity);
  const runtimesQuery = useAvailableAcpRuntimes({
    enabled: shouldWarmModelDiscovery,
  });
  const agentDefaults = useAgentDialogDefaults({
    open: shouldWarmModelDiscovery,
  });
  const settingsQuery = useCofounderSettingsQuery(activeCommunity?.id ?? null);
  const slots = useFunctionSlotsQuery(activeCommunity?.id ?? null);
  const companyJobHeadsQuery = useCompanyJobHeadsQuery(communityId);
  const companyJobHeads = companyJobHeadsQuery.data ?? [];
  const teamQuery = useCompanyTeamQuery(Boolean(activeCommunity));
  const profileQuery = useProfileQuery(Boolean(activeCommunity));
  const identityQuery = useIdentityQuery();
  const membershipQuery = useMyRelayMembershipQuery();
  const needsYouSummary = useNeedsYouSummary();
  const workerRunsQuery = useWorkerRunsQuery(null, { all: true });
  const mapShellEnabled = useMapShellEnabled();
  const enabled = settingsQuery.data?.settings.enabled ?? mapShellEnabled;
  const whatsappStatus = useWhatsAppStatusQuery(enabled);
  const channelsQuery = useChannelsQuery({ enabled: Boolean(activeCommunity) });
  const accessQuery = useCompanyAccessQuery(communityId);
  const managedAgentsQuery = useManagedAgentsQuery({
    enabled: Boolean(activeCommunity),
  });
  const members = teamQuery.data?.members ?? [];
  const pubkeys = members.map((member) => member.pubkey);
  const profilesQuery = useUsersBatchQuery(pubkeys, {
    enabled: pubkeys.length > 0,
  });
  const profiles = profilesQuery.data?.profiles ?? {};
  const scoutPubkey = useMemo(
    () => companyMapScoutPubkey(members, profiles),
    [members, profiles],
  );
  const companyName = activeCommunity?.name ?? "Company";
  const [baseHireFunctionId, setHireFunctionId] = useState<
    (typeof FUNCTION_ORDER)[number] | null
  >(null);
  // Team > Hire an agent arrives as `?hire=1`: open the chooser, then clear it so a reload
  // does not open it again.
  const navigate = useNavigate();
  const hireRequested = useSearch({
    strict: false,
    select: (search) => (search as { hire?: unknown }).hire === "1",
  });
  const [hireChooserOpen, setHireChooserOpen] = useState(false);
  const [hireAgentOverride, setHireAgentOverride] =
    useState<PrebuiltAgent | null>(null);
  const [hireJobId, setHireJobId] = useState<string | null>(null);
  const [ownAgentDraft, setOwnAgentDraft] = useState<OwnAgentDraft | null>(
    null,
  );
  useEffect(() => {
    if (!hireRequested) return;
    setHireChooserOpen(true);
    void navigate({
      to: ".",
      search: (previous: Record<string, unknown>) => ({
        ...previous,
        hire: undefined,
      }),
      replace: true,
    } as never);
  }, [hireRequested, navigate]);
  const [automaticHire, setAutomaticHire] = useState<{
    functionId: (typeof FUNCTION_ORDER)[number];
    hireId: string;
  } | null>(null);
  const attemptedAutomaticHiresRef = useRef(new Set<string>());
  const [recentPrebuiltHires, setRecentPrebuiltHires] = useState<
    Partial<Record<(typeof FUNCTION_ORDER)[number], PrebuiltHireCompletion>>
  >({});
  const [prebuiltHireStartups, setPrebuiltHireStartups] = useState<
    Partial<Record<string, PrebuiltHireStartup>>
  >({});
  useEffect(() => {
    attemptedAutomaticHiresRef.current.clear();
    setAutomaticHire(null);
    const restored: Partial<
      Record<(typeof FUNCTION_ORDER)[number], PrebuiltHireCompletion>
    > = {};
    const restoredStartups: Partial<Record<string, PrebuiltHireStartup>> = {};
    for (const functionId of FUNCTION_ORDER) {
      const completion = readPrebuiltHireCompletion(
        activeCommunity?.id,
        functionId,
      );
      if (completion) restored[functionId] = completion;
      const startup = readPrebuiltHireStartup(activeCommunity?.id, functionId);
      if (startup) restoredStartups[functionId] = startup;
    }
    for (const head of companyJobHeads) {
      if (head.state !== "filled" || !head.jobName) continue;
      const startup = readPrebuiltHireStartup(
        activeCommunity?.id,
        head.functionId,
        head.jobId,
      );
      if (startup)
        restoredStartups[`${head.functionId}:${head.jobId}`] = startup;
    }
    setRecentPrebuiltHires(restored);
    setPrebuiltHireStartups(restoredStartups);
  }, [activeCommunity?.id, companyJobHeads]);
  const receivePrebuiltHireStartupStatus = useCallback(
    (
      functionId: (typeof FUNCTION_ORDER)[number],
      jobId: string | null,
      status: PrebuiltHireStartup | null,
    ) => {
      const key = jobId ? `${functionId}:${jobId}` : functionId;
      setPrebuiltHireStartups((current) => {
        if (status) return { ...current, [key]: status };
        if (!current[key]) return current;
        const next = { ...current };
        delete next[key];
        return next;
      });
    },
    [],
  );
  const publishPrebuiltHireStartupStatus = useCallback(
    (
      sourceCommunityId: string,
      functionId: (typeof FUNCTION_ORDER)[number],
      jobId: string | null,
      status: PrebuiltHireStartup | null,
    ) => {
      if (activeCommunityIdRef.current !== sourceCommunityId) return;
      receivePrebuiltHireStartupStatus(functionId, jobId, status);
    },
    [receivePrebuiltHireStartupStatus],
  );
  const retryPrebuiltHireStart = useCallback(
    (functionId: (typeof FUNCTION_ORDER)[number], jobId?: string | null) => {
      const startup =
        prebuiltHireStartups[jobId ? `${functionId}:${jobId}` : functionId] ??
        readPrebuiltHireStartup(communityId, functionId, jobId);
      const signerPubkey = identityQuery.data?.pubkey;
      if (!startup || !communityId || !relayUrl || !signerPubkey) return;
      startPrebuiltHireAgent({
        agentId: startup.agentId,
        communityId,
        employeePubkey: startup.employeePubkey,
        functionId,
        hireId: startup.hireId,
        jobId: startup.jobId,
        onStatus: (status) =>
          publishPrebuiltHireStartupStatus(
            communityId,
            functionId,
            jobId ?? null,
            status,
          ),
        relayUrl,
        signerPubkey,
      });
    },
    [
      communityId,
      identityQuery.data?.pubkey,
      prebuiltHireStartups,
      publishPrebuiltHireStartupStatus,
      relayUrl,
    ],
  );
  useEffect(() => {
    if (
      !communityId ||
      !enabled ||
      accessQuery.isPending ||
      accessQuery.isError ||
      managedAgentsQuery.isPending ||
      managedAgentsQuery.isError
    ) {
      return;
    }
    let cancelled = false;
    const findAutomaticHire = async () => {
      try {
        for (const functionId of FUNCTION_ORDER) {
          const recovered = await findRecoverablePrebuiltHire(
            accessQuery.data?.slotHires ?? [],
            functionId,
            fetchCurrentCompanyHireHead,
          );
          if (cancelled || !recovered) continue;
          const employeePubkey = recovered.head.head.employeePubkey;
          const hasLocalEmployee = Boolean(
            employeePubkey &&
              managedAgentsQuery.data?.some(
                (agent) =>
                  agent.pubkey.toLowerCase() === employeePubkey.toLowerCase(),
              ),
          );
          const attemptKey = `${communityId}:${recovered.head.head.proposal.hireId}`;
          if (recovered.head.head.status === "approved" && hasLocalEmployee) {
            if (attemptedAutomaticHiresRef.current.has(attemptKey)) {
              if (
                automaticHire?.hireId === recovered.head.head.proposal.hireId
              ) {
                return;
              }
              continue;
            }
            setAutomaticHire({
              functionId,
              hireId: recovered.head.head.proposal.hireId,
            });
            return;
          }
        }
        if (!cancelled) setAutomaticHire(null);
      } catch {
        if (!cancelled) setAutomaticHire(null);
      }
    };
    void findAutomaticHire();
    return () => {
      cancelled = true;
    };
  }, [
    accessQuery.data?.slotHires,
    accessQuery.isError,
    accessQuery.isPending,
    automaticHire?.hireId,
    communityId,
    enabled,
    managedAgentsQuery.data,
    managedAgentsQuery.isError,
    managedAgentsQuery.isPending,
  ]);
  useEffect(() => {
    if (!automaticHire || baseHireFunctionId !== null || !communityId) return;
    const attemptKey = `${communityId}:${automaticHire.hireId}`;
    if (attemptedAutomaticHiresRef.current.has(attemptKey)) return;
    attemptedAutomaticHiresRef.current.add(attemptKey);
    setHireFunctionId(automaticHire.functionId);
  }, [automaticHire, baseHireFunctionId, communityId]);
  const scoutChannelId = useMemo(
    () => companyMapScoutChannelId(channelsQuery.data, scoutPubkey),
    [channelsQuery.data, scoutPubkey],
  );
  const openHeadChat = useCompanyMapHeadChat();
  const liveFunctionIds = useMemo(() => {
    const runningParentPubkeys = new Set(
      (workerRunsQuery.data ?? [])
        .filter((run) => workerEffectiveStatus(run) === "running")
        .map((run) => run.parentPubkey.toLowerCase()),
    );
    return FUNCTION_ORDER.filter((functionId) => {
      const slot = slots.find(
        (candidate) => candidate.functionId === functionId,
      );
      const runnerPubkey =
        slot?.state === "filled"
          ? slot.leadPubkey
          : slot?.state === "covered_by_scout"
            ? scoutPubkey
            : null;
      return (
        runnerPubkey !== null &&
        runningParentPubkeys.has(runnerPubkey.toLowerCase())
      );
    });
  }, [scoutPubkey, slots, workerRunsQuery.data]);

  if ((settingsQuery.isLoading && !mapShellEnabled) || teamQuery.isLoading) {
    return (
      <TeamPage testId="cofounder-company-map" title="Company map">
        <p aria-live="polite" className="text-sm text-muted-foreground">
          Loading the company map
        </p>
      </TeamPage>
    );
  }
  if ((settingsQuery.isError && !mapShellEnabled) || teamQuery.isError) {
    return (
      <TeamPage testId="cofounder-company-map" title="Company map">
        <div role="alert" className="space-y-3">
          <TeamPageTitle>Company map</TeamPageTitle>
          <p className="text-sm text-destructive">
            The company map could not load.
          </p>
          <button
            className="rounded-lg border border-border px-3 py-2 text-sm font-semibold hover:bg-muted focus-visible:outline focus-visible:outline-2 focus-visible:outline-primary"
            onClick={() => {
              void settingsQuery.refetch();
              void teamQuery.refetch();
            }}
            type="button"
          >
            Try again
          </button>
        </div>
      </TeamPage>
    );
  }
  const ownerName = profileQuery.data?.displayName?.trim() || "Owner";
  const canHirePrebuiltHeads = membershipQuery.data?.role === "owner";
  const hireFunctionId = ownAgentDraft?.functionId ?? baseHireFunctionId;
  const hireDepartmentSlot = slots.find(
    (slot) => slot.functionId === hireFunctionId,
  );
  const hireManager =
    hireDepartmentSlot?.state === "filled" && hireDepartmentSlot.leadPubkey
      ? (() => {
          const member = members.find(
            (candidate) =>
              candidate.pubkey.toLowerCase() ===
              hireDepartmentSlot.leadPubkey?.toLowerCase(),
          );
          return {
            name:
              member?.managedAgent?.name?.trim() ||
              member?.fallbackName?.trim() ||
              "Department head",
            pubkey: hireDepartmentSlot.leadPubkey,
          };
        })()
      : { name: "Scout", pubkey: scoutPubkey };
  const ownAgent = ownAgentDraft
    ? buildOwnCompanyAgent(ownAgentDraft, companyName, hireManager.name)
    : null;
  const dialogAgentOverride = ownAgent ?? hireAgentOverride;
  const dialogJobId = ownAgentDraft?.jobId ?? hireJobId;
  const dialogDefaultChannelId = scoutChannelId;
  const inheritedProvider = agentDefaults.inheritedDefaults.provider.value;
  const inheritedEnvVars = agentDefaults.inheritedEnvVars;

  return (
    <>
      {(runtimesQuery.data ?? []).map((runtime) => (
        <WorkerModelDiscoveryWarmup
          envVars={inheritedEnvVars}
          key={`${runtime.id}:${runtime.providerEnvVar ? inheritedProvider : ""}`}
          providerId={runtime.providerEnvVar ? inheritedProvider : ""}
          runtime={runtime}
        />
      ))}
      {!enabled ? (
        <p
          className="mx-auto mt-3 max-w-2xl rounded-xl border border-border bg-muted/40 px-4 py-3 text-sm text-muted-foreground"
          data-testid="cofounder-map-mode-off-notice"
        >
          Co-founder mode is off. You can still choose a head here, then turn it
          on in Settings when you are ready for the company to work with them.
        </p>
      ) : null}
      <CompanyMapBoard
        companyId={activeCommunity?.id}
        companyName={companyName}
        members={members}
        ownerAvatarUrl={profileQuery.data?.avatarUrl}
        ownerName={ownerName}
        ownerPubkey={identityQuery.data?.pubkey}
        profiles={profiles}
        relayUrl={relayUrl ?? undefined}
        scoutPubkey={scoutPubkey}
        canHirePrebuiltHeads={canHirePrebuiltHeads}
        onHireHead={setHireFunctionId}
        onHireAgent={() => setHireChooserOpen(true)}
        onRetryPrebuiltHireStart={retryPrebuiltHireStart}
        recentPrebuiltHires={recentPrebuiltHires}
        prebuiltHireStartups={prebuiltHireStartups}
        slots={slots}
        companyJobHeads={companyJobHeads}
        liveFunctionIds={liveFunctionIds}
        mapWindowDepth={mapWindowDepth}
        mapWindowJob={mapWindowJob}
        onMapWindowClose={onMapWindowClose}
        onMapWindowFit={onMapWindowFit}
        onOpenHeadChat={openHeadChat}
        summary={needsYouSummary.data}
        whatsAppChannelId={whatsappStatus.data?.outreachChannelId}
      />
      <HireHeadChooserDialog
        canHire={canHirePrebuiltHeads}
        companyJobHeads={companyJobHeads}
        members={members}
        onChooseHead={(functionId) => {
          setHireChooserOpen(false);
          setOwnAgentDraft(null);
          setHireAgentOverride(null);
          setHireJobId(null);
          setHireFunctionId(functionId);
        }}
        onChooseSpecialist={(functionId, agent, jobId) => {
          setHireChooserOpen(false);
          setOwnAgentDraft(null);
          setHireAgentOverride(agent);
          setHireJobId(jobId);
          setHireFunctionId(functionId);
        }}
        onChooseOwnAgent={(functionId) => {
          setHireChooserOpen(false);
          setHireAgentOverride(null);
          setHireJobId(null);
          const draft = newOwnAgentDraft(functionId);
          setOwnAgentDraft(draft);
          setHireFunctionId(functionId);
        }}
        onOpenChange={setHireChooserOpen}
        open={hireChooserOpen}
        slots={slots}
      />
      <PrebuiltHeadHireDialog
        autoFinishHireId={
          automaticHire?.functionId === hireFunctionId
            ? automaticHire.hireId
            : null
        }
        agent={dialogAgentOverride}
        defaultChannelId={dialogDefaultChannelId}
        functionId={hireFunctionId}
        jobId={dialogJobId}
        managerName={hireManager.name}
        managerPubkey={hireManager.pubkey}
        whatsappOutreachChannelId={whatsappStatus.data?.outreachChannelId}
        onOwnAgentDraftChange={(draft) => {
          setOwnAgentDraft(draft);
          setHireFunctionId(draft.functionId);
        }}
        ownAgentDraft={ownAgentDraft}
        onAgentStartupStatus={(functionId, jobId, status) => {
          if (!communityId) return;
          publishPrebuiltHireStartupStatus(
            communityId,
            functionId,
            jobId,
            status,
          );
        }}
        onCompleted={(completion) => {
          if (completion) {
            setRecentPrebuiltHires((current) => ({
              ...current,
              [completion.functionId]: completion,
            }));
          }
          setAutomaticHire((current) =>
            current?.functionId === completion?.functionId ? null : current,
          );
          setHireAgentOverride(null);
          setHireJobId(null);
          setOwnAgentDraft(null);
          setHireFunctionId(null);
        }}
        onOpenChange={(nextOpen) => {
          if (!nextOpen) {
            setHireAgentOverride(null);
            setHireJobId(null);
            setOwnAgentDraft(null);
            setHireFunctionId(null);
          }
        }}
        open={hireFunctionId !== null}
        ownerName={ownerName}
      />
    </>
  );
}
