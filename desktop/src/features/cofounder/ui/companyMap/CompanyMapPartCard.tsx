import type { FocusEvent } from "react";
import { Link } from "@tanstack/react-router";

import type { TeamMember } from "@/features/company-team/teamModels";
import { EmployeeAvatar } from "@/features/company-team/ui/EmployeeAvatar";
import type {
  FunctionId,
  FunctionSlotView,
} from "@/features/cofounder/cofounderRecords";
import {
  FUNCTION_DETAILS,
  FUNCTION_DESCRIPTIONS,
} from "@/features/cofounder/functions";
import { prebuiltHeadForFunction } from "@/features/cofounder/prebuiltAgents";
import { ownAgentJobsForMap } from "@/features/cofounder/ownAgentJobs";
import { prebuiltAgentAvatarDataUrl } from "@/features/cofounder/prebuiltAgentAvatar";
import type {
  PrebuiltHireCompletion,
  PrebuiltHireStartup,
} from "@/features/cofounder/prebuiltHireStorage";
import type { CompanyJobHead } from "@/features/cofounder/jobAssignments";

import { fullName, MapDoer, slotForFunction } from "./CompanyMapDoers";
import type { CompanyMapSummary, ProfileLookup } from "./companyMapTypes";

function partCountSentence(count: number): string {
  return count === 1
    ? "1 thing here needs you."
    : `${count} things here need you.`;
}

function countForPart(
  summary: CompanyMapSummary | undefined,
  functionId: FunctionId,
): number {
  return summary?.byPart[functionId] ?? 0;
}

export function PrebuiltHeadPreview({
  functionId,
}: {
  functionId: FunctionId;
}) {
  const head = prebuiltHeadForFunction(functionId);
  if (!head) return null;
  return (
    <div className="mt-2.5 flex items-center gap-3 rounded-[14px] bg-muted/50 p-3">
      <EmployeeAvatar
        className="size-10 rounded-full border-2 border-dashed border-border p-0.5"
        instance={prebuiltAgentAvatarDataUrl(head)}
        name={head.name}
        role={`Head of ${FUNCTION_DETAILS[functionId].name}`}
      />
      <div className="min-w-0">
        <div className="flex flex-wrap items-center gap-2">
          <p className="text-sm font-extrabold">{head.name}</p>
          <span className="inline-flex rounded-full bg-primary/10 px-2 py-0.5 text-2xs font-extrabold text-primary">
            Pre-built
          </span>
        </div>
        <p className="mt-0.5 truncate text-xs text-muted-foreground">
          {head.does[0]}
        </p>
      </div>
    </div>
  );
}

export function PrebuiltHiredHeadPreview({
  head,
  isPrebuilt,
  lead,
  leadName,
}: {
  head: NonNullable<ReturnType<typeof prebuiltHeadForFunction>>;
  isPrebuilt: boolean;
  lead: TeamMember | undefined;
  leadName: string | null;
}) {
  const name = leadName ?? head.name;
  const legacyTitle = lead?.position?.head.title ?? "Assigned lead";
  return (
    <div className="mt-2.5 flex items-center gap-3 rounded-[14px] bg-muted/50 p-3">
      <EmployeeAvatar
        className="size-10 rounded-full"
        instance={
          isPrebuilt
            ? (lead?.managedAgent?.avatarUrl ??
              prebuiltAgentAvatarDataUrl(head))
            : lead?.managedAgent?.avatarUrl
        }
        name={name}
        personaId={lead?.managedAgent?.personaId}
        profile={isPrebuilt ? null : lead ? undefined : null}
        pubkey={lead?.pubkey}
        role={head.name}
      />
      <div className="min-w-0">
        <div className="flex flex-wrap items-center gap-2">
          <p className="text-sm font-extrabold">{name}</p>
          {isPrebuilt ? (
            <span className="inline-flex rounded-full bg-emerald-500/10 px-2 py-0.5 text-2xs font-extrabold text-emerald-700 dark:text-emerald-300">
              Works here
            </span>
          ) : null}
        </div>
        <p className="mt-0.5 truncate text-xs text-muted-foreground">
          {isPrebuilt ? head.does[0] : legacyTitle}
        </p>
      </div>
    </div>
  );
}

export function PrebuiltJustHiredContent({
  head,
  lead,
  leadName,
  recentHire,
}: {
  head: NonNullable<ReturnType<typeof prebuiltHeadForFunction>>;
  lead: TeamMember | undefined;
  leadName: string | null;
  recentHire: PrebuiltHireCompletion;
}) {
  const name = leadName ?? head.name;
  return (
    <div className="flex items-start gap-3">
      <EmployeeAvatar
        className="size-10 rounded-full"
        instance={
          lead?.managedAgent?.avatarUrl ?? prebuiltAgentAvatarDataUrl(head)
        }
        name={name}
        personaId={lead?.managedAgent?.personaId}
        profile={null}
        pubkey={lead?.pubkey}
        role={head.name}
      />
      <div className="min-w-0">
        <div className="flex flex-wrap items-center gap-2">
          <h2 className="m-0 text-sm font-extrabold">{name}</h2>
          <span className="inline-flex rounded-full bg-emerald-500/10 px-2 py-0.5 text-2xs font-extrabold text-emerald-700 dark:text-emerald-300">
            Just hired
          </span>
        </div>
        <p className="mt-1 text-sm leading-5">{recentHire.firstMessage}</p>
      </div>
    </div>
  );
}

/** Shows the durable detached-start state and its one recovery action. */
export function PrebuiltHireStartupNotice({
  head,
  onRetry,
  startup,
}: {
  head: NonNullable<ReturnType<typeof prebuiltHeadForFunction>>;
  onRetry: () => void;
  startup: PrebuiltHireStartup;
}) {
  const failed = startup.status === "failed";
  return (
    <div
      className="mt-3 rounded-xl border border-border bg-muted/30 p-3 text-sm"
      data-testid={`cofounder-prebuilt-hire-startup-${startup.functionId}`}
      role={failed ? "alert" : "status"}
    >
      <p className="font-bold">
        {failed
          ? `${head.name} was hired but did not start.`
          : `Starting ${head.name}.`}
      </p>
      <p className="mt-1 text-muted-foreground">
        {failed
          ? startup.error
          : "You can keep using the company map while this head starts."}
      </p>
      {failed ? (
        <button
          className="mt-2 font-bold underline"
          onClick={onRetry}
          type="button"
        >
          Retry start
        </button>
      ) : null}
    </div>
  );
}

export function OwnAgentHireStartupNotice({
  functionId,
  jobId,
  jobName,
  onRetry,
  startup,
}: {
  functionId: FunctionId;
  jobId: string;
  jobName: string;
  onRetry: () => void;
  startup: PrebuiltHireStartup;
}) {
  const failed = startup.status === "failed";
  return (
    <div
      className="mt-3 rounded-xl border border-border bg-muted/30 p-3 text-sm"
      data-testid={`cofounder-own-agent-startup-${functionId}-${jobId}`}
      role={failed ? "alert" : "status"}
    >
      <p className="font-bold">
        {failed
          ? `${jobName} was hired but did not start.`
          : `Starting ${jobName}.`}
      </p>
      <p className="mt-1 text-muted-foreground">
        {failed
          ? startup.error
          : "You can keep using the company map while this agent starts."}
      </p>
      {failed ? (
        <button
          className="mt-2 font-bold underline"
          onClick={onRetry}
          type="button"
        >
          Retry start
        </button>
      ) : null}
    </div>
  );
}

export function CompanyMapPartCard({
  activePart,
  canHirePrebuiltHeads,
  members,
  onClose,
  onGroupBlur,
  onGroupFocus,
  onGroupMouseEnter,
  onGroupMouseLeave,
  onHireHead,
  onHireAgent,
  companyJobHeads,
  onRetryPrebuiltHireStart,
  ownerName,
  profiles,
  recentPrebuiltHires,
  prebuiltHireStartups,
  slots,
  summary,
}: {
  activePart: FunctionId | null;
  canHirePrebuiltHeads: boolean;
  members: TeamMember[];
  onClose: () => void;
  onGroupBlur: (event: FocusEvent<HTMLElement>, functionId: FunctionId) => void;
  onGroupFocus: (functionId: FunctionId) => void;
  onGroupMouseEnter: (functionId: FunctionId) => void;
  onGroupMouseLeave: () => void;
  onHireHead: (functionId: FunctionId) => void;
  onHireAgent: () => void;
  companyJobHeads: readonly CompanyJobHead[];
  onRetryPrebuiltHireStart: (
    functionId: FunctionId,
    jobId?: string | null,
  ) => void;
  ownerName: string;
  profiles: ProfileLookup;
  recentPrebuiltHires?: Partial<Record<FunctionId, PrebuiltHireCompletion>>;
  prebuiltHireStartups?: Partial<Record<string, PrebuiltHireStartup>>;
  slots: FunctionSlotView[];
  summary: CompanyMapSummary | undefined;
}) {
  const name = ownerName.trim().split(/\s+/)[0] || "there";
  if (!activePart) {
    return (
      <section
        aria-label="Your day"
        className="company-map-card"
        data-testid="cofounder-map-home-card"
      >
        <div className="company-map-card-intro">
          <MapDoer className="company-map-card-avatar" scout />
          <p>
            {summary ? (
              summary.total > 0 ? (
                <>
                  Good day, {name}.{" "}
                  {summary.total === 1
                    ? "1 thing needs your yes."
                    : `${summary.total} things need your yes.`}
                </>
              ) : (
                <>Good day, {name}. Nothing needs your yes right now.</>
              )
            ) : (
              <span
                aria-live="polite"
                data-testid="cofounder-map-summary-loading"
              >
                Loading what needs your yes.
              </span>
            )}
          </p>
        </div>
        {summary && summary.total > 0 ? (
          <Link className="company-map-primary-action" to="/today/needs-you">
            See them
          </Link>
        ) : null}
        {canHirePrebuiltHeads ? (
          <button
            className="company-map-secondary-action"
            data-testid="cofounder-map-hire-agent"
            onClick={onHireAgent}
            type="button"
          >
            Hire an agent
          </button>
        ) : null}
      </section>
    );
  }

  const detail = FUNCTION_DETAILS[activePart];
  const slot = slotForFunction(activePart, slots);
  const count = countForPart(summary, activePart);
  const lead =
    slot.state === "filled" && slot.leadPubkey
      ? members.find(
          (member) =>
            member.pubkey.toLowerCase() === slot.leadPubkey?.toLowerCase(),
        )
      : undefined;
  const leadName = lead ? fullName(lead, profiles) : null;
  const head = prebuiltHeadForFunction(activePart);
  const recentHire =
    slot.state === "filled" &&
    slot.leadPubkey &&
    recentPrebuiltHires?.[activePart]?.employeePubkey.toLowerCase() ===
      slot.leadPubkey.toLowerCase()
      ? (recentPrebuiltHires[activePart] ?? null)
      : null;
  const isPrebuiltLead = Boolean(
    slot.state === "filled" &&
      head &&
      (lead?.managedAgent?.name === head.name || recentHire !== null),
  );
  const canHireHead = Boolean(
    slot.state !== "filled" && head && canHirePrebuiltHeads,
  );
  const candidateStartup = prebuiltHireStartups?.[activePart];
  const startup =
    candidateStartup &&
    (!recentHire ||
      (candidateStartup.hireId === recentHire.hireId &&
        candidateStartup.employeePubkey.toLowerCase() ===
          recentHire.employeePubkey.toLowerCase()))
      ? candidateStartup
      : null;
  const ownJobStartups = ownAgentJobsForMap(companyJobHeads, members)
    .filter((job) => job.functionId === activePart)
    .flatMap((job) => {
      const jobStartup = prebuiltHireStartups?.[`${activePart}:${job.jobId}`];
      return jobStartup
        ? [{ job, startup: jobStartup, jobName: job.name }]
        : [];
    });
  const summaryLine =
    slot.state === "filled" && leadName
      ? isPrebuiltLead
        ? `${leadName} is your ${lead?.position?.head.title ?? head?.name}. ${leadName} does every job here that has no specialist of its own.`
        : `${leadName} runs ${detail.name}. ${leadName} does every job here that has no specialist of its own.`
      : `Scout runs ${detail.name} for now.`;

  if (recentHire && head) {
    return (
      <section
        aria-label={`${detail.name} part details`}
        className="company-map-card company-map-card--part"
        data-map-group={activePart}
        data-testid="cofounder-map-part-card"
        onBlur={(event) => onGroupBlur(event, activePart)}
        onFocus={() => onGroupFocus(activePart)}
        onMouseEnter={() => onGroupMouseEnter(activePart)}
        onMouseLeave={onGroupMouseLeave}
      >
        <PrebuiltJustHiredContent
          head={head}
          lead={lead}
          leadName={leadName}
          recentHire={recentHire}
        />
        {ownJobStartups.map(({ job, startup: ownStartup, jobName }) => (
          <OwnAgentHireStartupNotice
            functionId={activePart}
            jobId={job.jobId}
            jobName={jobName}
            key={job.jobId}
            onRetry={() => onRetryPrebuiltHireStart(activePart, job.jobId)}
            startup={ownStartup}
          />
        ))}
        {startup ? (
          <PrebuiltHireStartupNotice
            head={head}
            onRetry={() => onRetryPrebuiltHireStart(activePart)}
            startup={startup}
          />
        ) : null}
        <div className="company-map-card-actions">
          <Link
            className="company-map-primary-action"
            params={{ channelId: recentHire.directChannelId }}
            to="/channels/$channelId"
          >
            Open direct chat
          </Link>
          <button
            className="company-map-secondary-action"
            onClick={onClose}
            type="button"
          >
            Close
          </button>
        </div>
      </section>
    );
  }

  return (
    <section
      aria-label={`${detail.name} part details`}
      className="company-map-card company-map-card--part"
      data-map-group={activePart}
      data-testid="cofounder-map-part-card"
      onBlur={(event) => onGroupBlur(event, activePart)}
      onFocus={() => onGroupFocus(activePart)}
      onMouseEnter={() => onGroupMouseEnter(activePart)}
      onMouseLeave={onGroupMouseLeave}
    >
      <p className="company-map-card-eyebrow">Part of your company</p>
      <h2>{detail.name}</h2>
      <p className="company-map-card-copy">
        {FUNCTION_DESCRIPTIONS[activePart]} {summaryLine}
        {count > 0 ? ` ${partCountSentence(count)}` : ""}
      </p>
      {slot.state !== "filled" ? (
        <PrebuiltHeadPreview functionId={activePart} />
      ) : null}
      {startup && head ? (
        <PrebuiltHireStartupNotice
          head={head}
          onRetry={() => onRetryPrebuiltHireStart(activePart)}
          startup={startup}
        />
      ) : null}
      {ownJobStartups.map(({ job, startup: ownStartup, jobName }) => (
        <OwnAgentHireStartupNotice
          functionId={activePart}
          jobId={job.jobId}
          jobName={jobName}
          key={job.jobId}
          onRetry={() => onRetryPrebuiltHireStart(activePart, job.jobId)}
          startup={ownStartup}
        />
      ))}
      {slot.state === "filled" && head ? (
        <PrebuiltHiredHeadPreview
          head={head}
          isPrebuilt={isPrebuiltLead}
          lead={lead}
          leadName={leadName}
        />
      ) : null}
      <div className="company-map-card-actions">
        {canHireHead && head ? (
          <button
            className="company-map-primary-action"
            data-testid={`cofounder-hire-head-${activePart}`}
            onClick={() => onHireHead(activePart)}
            type="button"
          >
            Hire {head.name}
          </button>
        ) : null}
        <button
          className="company-map-secondary-action"
          onClick={onClose}
          type="button"
        >
          Close
        </button>
      </div>
    </section>
  );
}
