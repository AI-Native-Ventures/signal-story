import * as React from "react";
import { ArrowRight, ChevronDown, Clock3, UserRound } from "lucide-react";

import { useBusinessRecords } from "@/features/discovery/useBusinessRecords";
import { BusinessLogoMark } from "@/features/discovery/BusinessLogoMark";
import { customerActions } from "@/features/cofounder/customerActions";
import {
  useCustomerRecordAction,
  useCustomerRecords,
} from "@/features/cofounder/customerHooks";
import { useCustomerRecordCapabilities } from "@/features/cofounder/customerRecordAccess";
import { useCommunities } from "@/features/communities/useCommunities";
import { useMyRelayMembershipLookupQuery } from "@/features/community-members/hooks";
import { useProfileQuery } from "@/features/profile/hooks";
import { Button } from "@/shared/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/shared/ui/dropdown-menu";
import {
  type CallBriefDialogTarget,
  useCallAssigneeNames,
  WhatsAppCallBriefDialog,
  WhatsAppCallBriefSummary,
} from "./WhatsAppCallBriefDialog";
import {
  type DesignBriefDialogTarget,
  useDesignerNames,
  WhatsAppDesignBriefDialog,
  WhatsAppDesignCardActions,
} from "./WhatsAppDesignBriefDialog";
import {
  formatWhatsAppNumber,
  type WhatsAppContact,
  type WhatsAppNotContactedLead,
  type WhatsAppStage,
} from "./whatsappOutreachModels";
import { useWhatsAppContactUpdate } from "./whatsappContactUpdate";
import {
  useWhatsAppContactsQuery,
  useWhatsAppDraftsQuery,
  useWhatsAppNotContactedQuery,
  useWhatsAppStageCountsQuery,
  useWhatsAppStatusQuery,
} from "./whatsappOutreachQueries";
import { PipelineRevealList } from "./PipelineRevealList";
import { WhatsAppSendHealthBanner } from "./WhatsAppSendHealthNotice";
import { canManageWhatsAppContact } from "./whatsappContactAccess";
import {
  isWhatsAppPipelineStage,
  pipelineStageTotal,
  WHATSAPP_MANUAL_STAGES,
  WHATSAPP_PIPELINE_STAGES,
  WHATSAPP_STAGE_LABELS,
} from "./whatsappOutreachStages";
import {
  buildCustomerRecordIndex,
  createOutreachIdentityResolver,
  customerRecordFromIndex,
  customerRecordNextStep,
  resolveOutreachContactIdentity,
} from "./outreachDeskUtils";
import { MapOutreachDeskHeaderAction } from "./MapOutreachDesk";
import { WhatsAppRateLimitNotice } from "./WhatsAppRateLimitNotice";
import { isRelayHttpRateLimitError } from "@/shared/api/relayHttpRequestGate";

type Props = {
  channelIsMember: boolean;
  mapDesk?: boolean;
  onOpenChat: (waId: string) => void;
  onOpenLead: (leadId: string) => void;
};

function pipelineStage(contact: WhatsAppContact): WhatsAppStage {
  return contact.lastOutboundState === "failed" && contact.stage === "none"
    ? "contacted"
    : contact.stage;
}

function nextStep(
  contact: WhatsAppContact,
  hasDraft: boolean,
  customerStep: string | null,
  personName: string,
) {
  if (contact.deliveryFailure) return contact.deliveryFailure.summary;
  if (contact.lastOutboundState === "failed") {
    return (
      contact.lastFailureSummary ?? "Send failed. Open the chat to review it."
    );
  }
  if (contact.stage === "queued") return null;
  if (contact.stage === "contacted") {
    return contact.lastOutboundState
      ? `Waiting for a reply, ${contact.lastOutboundState}`
      : null;
  }
  if (contact.stage === "replied") {
    return hasDraft ? "Scout drafted a reply" : "Reply needed";
  }
  if (contact.stage === "wants_call" || contact.stage === "ready_to_call") {
    return `Call ${personName}`;
  }
  return customerStep;
}

function relativeContactDay(value: string | null): string | null {
  if (!value) return null;
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return null;
  const dayStamp = (input: Date) => {
    const parts = new Intl.DateTimeFormat("en-CA", {
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
      timeZone: "Africa/Johannesburg",
    }).formatToParts(input);
    const fields = Object.fromEntries(
      parts
        .filter((part) => part.type !== "literal")
        .map((part) => [part.type, Number(part.value)]),
    );
    return Date.UTC(fields.year, fields.month - 1, fields.day);
  };
  const days = Math.max(
    0,
    Math.floor((dayStamp(new Date()) - dayStamp(date)) / 86_400_000),
  );
  if (days === 0) return "today";
  if (days === 1) return "yesterday";
  return `${days} days ago`;
}

/** The latest function under a reference that never changes, so memoized cards stay still. */
function useStableCallback<Args extends unknown[], Result>(
  callback: (...args: Args) => Result,
): (...args: Args) => Result {
  const latest = React.useRef(callback);
  latest.current = callback;
  return React.useCallback((...args: Args) => latest.current(...args), []);
}

/** Clears the drop highlight on every column. Set on the element, never in React state. */
function clearDropTargets(from: Element) {
  for (const node of from
    .closest(".c3wa-pipeline-columns")
    ?.querySelectorAll("[data-drop-target]") ?? []) {
    node.removeAttribute("data-drop-target");
  }
}

/**
 * One card. Memoized: with hundreds of cards in a column, a drag, a drop or one contact
 * changing must redraw only the card that changed, so every prop is a value or a reference
 * that stays the same while the card does.
 */
const PipelineCard = React.memo(function PipelineCard({
  assigneeName,
  canApprove,
  contact,
  canEdit,
  designerName,
  hasDraft,
  identity,
  customerStep,
  onEditCallBrief,
  onMove,
  onOpenChat,
  onOpenLead,
  onRedoDesign,
}: {
  /** Who has the call, when the contact has a call brief that names a person. */
  assigneeName: string | null;
  /** Owners and admins approve a design. Nobody else does. */
  canApprove: boolean;
  contact: WhatsAppContact;
  /** Who designs this lead, when its design brief names an agent. */
  designerName: string | null;
  canEdit: boolean;
  hasDraft: boolean;
  identity: ReturnType<typeof resolveOutreachContactIdentity>;
  customerStep: string | null;
  onEditCallBrief: (contact: WhatsAppContact) => void;
  onMove: (contact: WhatsAppContact, stage: WhatsAppStage) => void;
  onOpenChat: (waId: string) => void;
  onOpenLead: (leadId: string) => void;
  onRedoDesign: (contact: WhatsAppContact) => void;
}) {
  const effectiveStage = pipelineStage(contact);
  const isQueued = contact.stage === "queued";
  const stageLabel = contact.deliveryFailure
    ? "Not delivered"
    : contact.lastOutboundState === "failed"
      ? "Send failed"
      : isQueued
        ? "Queued"
        : WHATSAPP_STAGE_LABELS[effectiveStage];
  const primaryName = identity.displayName;
  const step = nextStep(
    contact,
    hasDraft,
    customerStep,
    identity.personName || primaryName,
  );
  const contactedOn = relativeContactDay(contact.lastContactedAt);
  const queuedLeadId = isQueued ? identity.leadId : null;
  const queueSource = `Queued from ${contact.queuedFrom ?? "Outreach queue"}`;
  // The column or pile already names the stage. The chip is kept for what the column does
  // not say: a send that failed.
  const sendFailed =
    contact.lastOutboundState === "failed" || Boolean(contact.deliveryFailure);
  const readyToCall = contact.stage === "ready_to_call";
  return (
    <article
      className="c3wa-pipeline-card"
      data-testid={`outreach-pipeline-card-${contact.waId}`}
      draggable={canEdit}
      onDragEnd={(event) => {
        event.currentTarget.classList.remove("is-dragging");
        clearDropTargets(event.currentTarget);
      }}
      onDragStart={(event) => {
        event.dataTransfer.effectAllowed = "move";
        event.dataTransfer.setData("text/plain", contact.waId);
        event.currentTarget.classList.add("is-dragging");
      }}
    >
      <div className="c3wa-pipeline-card-head">
        <span aria-hidden="true" className="c3wa-pipeline-logo">
          {identity.isLinked ? (
            <BusinessLogoMark
              className="c3wa-desk-logo-mark"
              logoUrl={identity.logoUrl}
              name={primaryName}
              placePhotoUrl={identity.placePhotoUrl}
              website={identity.website}
            />
          ) : (
            <UserRound size={18} />
          )}
        </span>
        <div className="c3wa-pipeline-card-copy">
          <h3 title={primaryName}>{primaryName}</h3>
          {identity.personName ? <p>{identity.personName}</p> : null}
        </div>
        {canEdit ? (
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button
                aria-label={`Move ${primaryName} to another stage`}
                className="c3wa-pipeline-move-trigger"
                data-testid={`outreach-move-${contact.waId}`}
                size="sm"
                type="button"
                variant="outline"
              >
                <span className="c3wa-sr-only">Move to</span>
                <ChevronDown aria-hidden="true" size={14} />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" aria-label="Move to stage">
              {WHATSAPP_MANUAL_STAGES.map((stage) => (
                <DropdownMenuItem
                  key={stage}
                  disabled={stage === contact.stage}
                  onSelect={() => onMove(contact, stage)}
                >
                  {WHATSAPP_STAGE_LABELS[stage]}
                </DropdownMenuItem>
              ))}
              {readyToCall || contact.callBrief ? (
                <>
                  <DropdownMenuSeparator />
                  <DropdownMenuItem onSelect={() => onEditCallBrief(contact)}>
                    Edit call brief
                  </DropdownMenuItem>
                </>
              ) : null}
            </DropdownMenuContent>
          </DropdownMenu>
        ) : null}
      </div>
      {identity.isLinked || isQueued ? (
        <p className="c3wa-pipeline-phone">
          {formatWhatsAppNumber(contact.e164)}
        </p>
      ) : null}
      {isQueued ? (
        <p
          className="c3wa-pipeline-last-contacted is-queue-source"
          title={queueSource}
        >
          <Clock3 aria-hidden="true" size={12} />
          <span>{queueSource}</span>
        </p>
      ) : contactedOn ? (
        <p className="c3wa-pipeline-last-contacted">
          <Clock3 aria-hidden="true" size={12} />
          Last contacted {contactedOn}
        </p>
      ) : null}
      {!identity.isLinked ? (
        <span className="c3wa-contact-unlinked-chip">
          Not linked to a business
        </span>
      ) : null}
      {readyToCall ? (
        <WhatsAppCallBriefSummary
          assigneeName={assigneeName}
          brief={contact.callBrief}
          showUnassigned
        />
      ) : null}
      <WhatsAppDesignCardActions
        businessName={primaryName}
        canApprove={canApprove}
        canEdit={canEdit}
        contact={contact}
        designerName={designerName}
        onRedo={onRedoDesign}
      />
      {sendFailed || step ? (
        <div className="c3wa-pipeline-card-foot">
          {sendFailed ? (
            <span className="c3wa-pipeline-stage-chip is-failed">
              {stageLabel}
            </span>
          ) : null}
          {step ? (
            contact.stage === "wants_call" || readyToCall ? (
              <a
                className="c3wa-pipeline-next-step"
                href={`tel:+${contact.waId.replace(/\D/gu, "")}`}
              >
                <ArrowRight aria-hidden="true" size={12} />
                {step}
              </a>
            ) : (
              <span className="c3wa-pipeline-next-step">
                <ArrowRight aria-hidden="true" size={12} />
                {step}
              </span>
            )
          ) : null}
        </div>
      ) : null}
      {isQueued ? (
        queuedLeadId ? (
          <Button
            className="c3wa-pipeline-open-chat"
            onClick={() => onOpenLead(queuedLeadId)}
            size="sm"
            type="button"
            variant="ghost"
          >
            Open lead
          </Button>
        ) : null
      ) : (
        <Button
          className="c3wa-pipeline-open-chat"
          onClick={() => onOpenChat(contact.waId)}
          size="sm"
          type="button"
          variant="ghost"
        >
          Open chat
        </Button>
      )}
    </article>
  );
});

function NotContactedCard({
  lead,
  onOpenLead,
}: {
  lead: WhatsAppNotContactedLead;
  onOpenLead: (leadId: string) => void;
}) {
  const lists = [
    ...lead.listNames,
    ...(lead.otherListCount > 0 ? [`+${lead.otherListCount} more`] : []),
  ];
  return (
    <article
      className="c3wa-pipeline-card"
      data-testid={`outreach-not-contacted-card-${lead.leadId}`}
      draggable={false}
    >
      <div className="c3wa-pipeline-card-head">
        <span aria-hidden="true" className="c3wa-pipeline-logo">
          <BusinessLogoMark
            className="c3wa-desk-logo-mark"
            logoUrl={lead.logoUrl}
            name={lead.businessName}
            placePhotoUrl={lead.placePhotoUrl}
            website={lead.website}
          />
        </span>
        <div className="c3wa-pipeline-card-copy">
          <h3 title={lead.businessName}>{lead.businessName}</h3>
        </div>
      </div>
      <p className="c3wa-pipeline-phone">{formatWhatsAppNumber(lead.phone)}</p>
      <p className="c3wa-not-contacted-lists text-2xs" title={lists.join(", ")}>
        {lists.length > 0 ? `Lists: ${lists.join(", ")}` : "Outreach list"}
      </p>
      <Button
        className="c3wa-pipeline-open-chat"
        onClick={() => onOpenLead(lead.leadId)}
        size="sm"
        type="button"
        variant="ghost"
      >
        Open lead
      </Button>
    </article>
  );
}

export function OutreachPipeline({
  channelIsMember,
  mapDesk = false,
  onOpenChat,
  onOpenLead,
}: Props) {
  const { activeCommunity } = useCommunities();
  const businessName = activeCommunity?.name.trim() || "This business";
  const statusQuery = useWhatsAppStatusQuery(true, true);
  const connected = statusQuery.data?.connected === true;
  const contactsQuery = useWhatsAppContactsQuery(connected, true);
  // A failed or unavailable count leaves `null`; the columns then show the loaded numbers.
  const stageCounts = useWhatsAppStageCountsQuery(connected, true).data ?? null;
  const draftsQuery = useWhatsAppDraftsQuery(connected, true);
  const business = useBusinessRecords({ createIfMissing: false });
  const customerRecords = useCustomerRecords(true);
  const customerAccess = useCustomerRecordCapabilities();
  const customerAction = useCustomerRecordAction();
  const membership = useMyRelayMembershipLookupQuery();
  const profile = useProfileQuery();
  const updateContact = useWhatsAppContactUpdate();
  const [searchTerm, setSearchTerm] = React.useState("");
  const [actionError, setActionError] = React.useState("");
  const [callBriefTarget, setCallBriefTarget] =
    React.useState<CallBriefDialogTarget | null>(null);
  const [designTarget, setDesignTarget] =
    React.useState<DesignBriefDialogTarget | null>(null);
  const role = membership.data?.membership?.role;
  const canManage =
    membership.data?.membershipRequired === false ||
    role === "owner" ||
    role === "admin";
  const canEdit = canManageWhatsAppContact({
    role,
    isOutreachMember: channelIsMember,
    isManagedAgent: Boolean(profile.data?.ownerPubkey),
    ownerPubkey: profile.data?.ownerPubkey,
  });
  const contacts = React.useMemo(
    () => contactsQuery.data ?? [],
    [contactsQuery.data],
  );
  const search = searchTerm.trim().toLocaleLowerCase();
  const notContactedQuery = useWhatsAppNotContactedQuery(search);
  const notContactedPages = notContactedQuery.data?.pages ?? [];
  const notContactedSupported = notContactedPages[0]?.supported !== false;
  const notContactedLeads = React.useMemo(
    () => notContactedPages.flatMap((page) => page.leads),
    [notContactedPages],
  );
  const notContactedCount = notContactedPages[0]?.notContacted ?? null;
  const notContactedErrorMessage =
    notContactedQuery.error instanceof Error
      ? notContactedQuery.error.message
      : "Please try again.";
  const assigneeNameFor = useCallAssigneeNames(contacts);
  const designerNameFor = useDesignerNames(contacts);
  const drafts = draftsQuery.data;
  const draftIds = React.useMemo(
    () => new Set((drafts ?? []).map((draft) => draft.waId)),
    [drafts],
  );
  // Everything below is worked out once per change of the list, the records or the search, not
  // once per draw: a drag or a dialog opening must not walk hundreds of contacts again.
  const identityOf = React.useRef(createOutreachIdentityResolver()).current;
  const { eligible, byStage } = React.useMemo(() => {
    const eligibleContacts = contacts.filter((contact) => {
      const inPipeline =
        isWhatsAppPipelineStage(pipelineStage(contact)) ||
        contact.stage === "no_thanks" ||
        contact.stage === "stopped" ||
        contact.stage === "not_on_whatsapp";
      if (!inPipeline) return false;
      if (!search) return true;
      const identity = identityOf(contact, business.records);
      return `${identity.displayName} ${contact.e164} ${contact.profileName ?? ""}`
        .toLocaleLowerCase()
        .includes(search);
    });
    const grouped = new Map<WhatsAppStage, WhatsAppContact[]>();
    for (const contact of eligibleContacts) {
      const stage = pipelineStage(contact);
      if (!isWhatsAppPipelineStage(stage)) continue;
      const column = grouped.get(stage);
      if (column) column.push(contact);
      else grouped.set(stage, [contact]);
    }
    return {
      eligible: eligibleContacts,
      byStage: grouped,
    };
  }, [business.records, contacts, identityOf, search]);
  const collapsedStages = ["no_thanks", "stopped", "not_on_whatsapp"] as const;
  const records = customerRecords.data;
  const recordIndex = React.useMemo(
    () => buildCustomerRecordIndex(records ?? []),
    [records],
  );
  const stageTotal = (stage: WhatsAppStage, loadedCount: number) =>
    pipelineStageTotal({
      stage,
      loadedCount,
      searching: search.length > 0,
      counts: stageCounts,
    });
  const stableOpenChat = useStableCallback(onOpenChat);
  const stableOpenLead = useStableCallback(onOpenLead);
  const stableMove = useStableCallback(
    (contact: WhatsAppContact, stage: WhatsAppStage) =>
      void move(contact, stage),
  );
  const stableEditCallBrief = useStableCallback((contact: WhatsAppContact) =>
    openCallBrief(contact, "edit"),
  );
  const stableRedoDesign = useStableCallback((contact: WhatsAppContact) =>
    openDesignBrief(contact, "redo"),
  );
  const renderPipelineCard = (contact: WhatsAppContact) => {
    const businessIdentity = identityOf(contact, business.records);
    const record = customerRecordFromIndex(
      contact,
      businessIdentity,
      recordIndex,
    );
    return (
      <PipelineCard
        assigneeName={assigneeNameFor(contact.callBrief)}
        canApprove={canManage}
        canEdit={canEdit}
        contact={contact}
        customerStep={customerRecordNextStep(record)}
        designerName={designerNameFor(contact.designBrief)}
        hasDraft={draftIds.has(contact.waId)}
        identity={businessIdentity}
        key={contact.waId}
        onEditCallBrief={stableEditCallBrief}
        onMove={stableMove}
        onOpenChat={stableOpenChat}
        onOpenLead={stableOpenLead}
        onRedoDesign={stableRedoDesign}
      />
    );
  };
  const renderNotContactedCard = (lead: WhatsAppNotContactedLead) => (
    <NotContactedCard
      key={lead.leadId}
      lead={lead}
      onOpenLead={stableOpenLead}
    />
  );
  const notContactedColumn = notContactedSupported ? (
    <section
      aria-labelledby="pipeline-heading-not-contacted"
      className="c3wa-pipeline-column"
      data-stage="not_contacted"
      data-testid="outreach-pipeline-not-contacted"
    >
      <header>
        <h2 id="pipeline-heading-not-contacted">Not contacted</h2>
        <span data-testid="outreach-not-contacted-count">
          {notContactedCount ?? "…"}
        </span>
      </header>
      {notContactedQuery.isPending ? (
        <p className="c3wa-pipeline-empty-stage" role="status">
          Loading leads…
        </p>
      ) : notContactedQuery.isError ? (
        <p className="c3wa-pipeline-empty-stage" role="alert">
          Could not load leads. {notContactedErrorMessage}
        </p>
      ) : notContactedLeads.length ? (
        notContactedLeads.map(renderNotContactedCard)
      ) : (
        <p className="c3wa-pipeline-empty-stage">No leads to contact</p>
      )}
      {notContactedQuery.hasNextPage ? (
        <Button
          className="c3wa-not-contacted-load-more"
          disabled={notContactedQuery.isFetchingNextPage}
          onClick={() => void notContactedQuery.fetchNextPage()}
          size="sm"
          type="button"
          variant="outline"
        >
          {notContactedQuery.isFetchingNextPage
            ? "Loading more…"
            : notContactedQuery.isFetchNextPageError
              ? "Try again"
              : "Load 50 more"}
        </Button>
      ) : null}
    </section>
  ) : null;

  /** Approved for Design is never a bare move: the form asks for the designer and the brief. */
  function openDesignBrief(
    contact: WhatsAppContact,
    mode: DesignBriefDialogTarget["mode"],
  ) {
    if (!canEdit) return;
    setActionError("");
    setDesignTarget({
      contact,
      mode,
      name: resolveOutreachContactIdentity(contact, business.records)
        .displayName,
    });
  }

  /** Ready to call is never a bare move: the form asks for the link, description and person. */
  function openCallBrief(contact: WhatsAppContact, mode: "ready" | "edit") {
    if (!canEdit) return;
    setActionError("");
    setCallBriefTarget({
      contact,
      mode,
      name: resolveOutreachContactIdentity(contact, business.records)
        .displayName,
    });
  }

  /**
   * Moves a lead. The card is in its new column before the relay is asked (see
   * `useWhatsAppContactUpdate`); a refusal puts it back and says so in one line.
   */
  async function move(contact: WhatsAppContact, stage: WhatsAppStage) {
    if (!canEdit || pipelineStage(contact) === stage) return;
    if (stage === "ready_to_call") {
      openCallBrief(contact, "ready");
      return;
    }
    if (stage === "approved_for_design") {
      openDesignBrief(
        contact,
        contact.stage === "design_ready" ? "redo" : "approve",
      );
      return;
    }
    setActionError("");
    try {
      let beforeSend: (() => Promise<void>) | undefined;
      if (stage === "call_booked") {
        if (customerRecords.isPending || customerRecords.isError) {
          throw new Error(
            "Customer records must load before booking this call.",
          );
        }
        const identity = identityOf(contact, business.records);
        const record = customerRecordFromIndex(contact, identity, recordIndex);
        if (record && customerAccess.canWrite) {
          beforeSend = async () => {
            await customerAction.mutateAsync(
              customerActions.recordMilestone(record, {
                milestoneKind: "call_booked",
                at: Math.floor(Date.now() / 1000),
              }),
            );
          };
        }
      }
      await updateContact(contact.waId, { stage }, beforeSend);
    } catch (cause) {
      setActionError(
        cause instanceof Error ? cause.message : "Could not move this contact.",
      );
    }
  }

  function handleDrop(
    event: React.DragEvent<HTMLElement>,
    stage: WhatsAppStage,
  ) {
    if (!canEdit || stage === "queued") return;
    event.preventDefault();
    clearDropTargets(event.currentTarget);
    const waId = event.dataTransfer.getData("text/plain");
    const contact = contacts.find((candidate) => candidate.waId === waId);
    if (contact) void move(contact, stage);
  }

  /**
   * The column a card would land in lights up while it is over it. The light is an attribute
   * set on the column itself, not React state: a drag fires these events many times a second,
   * and none of them may redraw the cards.
   */
  function dropTargetHandlers(stage: WhatsAppStage) {
    const accepts = canEdit && stage !== "queued";
    return {
      onDragEnter: (event: React.DragEvent<HTMLElement>) => {
        if (!accepts) return;
        event.preventDefault();
        event.currentTarget.setAttribute("data-drop-target", "true");
      },
      onDragOver: (event: React.DragEvent<HTMLElement>) => {
        if (!accepts) return;
        event.preventDefault();
        event.dataTransfer.dropEffect = "move";
      },
      onDragLeave: (event: React.DragEvent<HTMLElement>) => {
        const next = event.relatedTarget;
        if (next instanceof Node && event.currentTarget.contains(next)) return;
        event.currentTarget.removeAttribute("data-drop-target");
      },
      onDrop: (event: React.DragEvent<HTMLElement>) => handleDrop(event, stage),
    };
  }

  if (
    contactsQuery.isError &&
    !isRelayHttpRateLimitError(contactsQuery.error)
  ) {
    return (
      <div className="c3wa-root c3wa-desk-error-panel" role="alert">
        Pipeline could not be loaded.{" "}
        {contactsQuery.error instanceof Error
          ? contactsQuery.error.message
          : "Please try again."}
      </div>
    );
  }

  const pipelineSearch = (
    <label className="c3wa-pipeline-search">
      <span className="c3wa-sr-only">Search pipeline</span>
      <input
        onChange={(event) => setSearchTerm(event.currentTarget.value)}
        placeholder="Find a business"
        type="search"
        value={searchTerm}
      />
    </label>
  );

  return (
    <main
      className={`c3wa-root c3wa-desk c3wa-pipeline${mapDesk ? " is-map-desk" : ""}`}
      data-testid="outreach-desk-pipeline"
    >
      {mapDesk ? (
        <MapOutreachDeskHeaderAction>
          {pipelineSearch}
        </MapOutreachDeskHeaderAction>
      ) : (
        <header className="c3wa-desk-page-head">
          <div>
            <p className="c3wa-desk-eyebrow">{businessName} · WhatsApp</p>
            <h1>Pipeline</h1>
            <p>Move conversations forward as the work happens.</p>
          </div>
          {pipelineSearch}
        </header>
      )}
      {!mapDesk ? <WhatsAppRateLimitNotice /> : null}
      {statusQuery.data ? (
        <WhatsAppSendHealthBanner
          canManage={canManage}
          status={statusQuery.data}
        />
      ) : null}
      {actionError ? (
        <p className="c3wa-desk-error" role="alert">
          {actionError}
        </p>
      ) : null}
      {contactsQuery.isPending ? (
        <p className="c3wa-desk-empty" role="status">
          Loading pipeline…
        </p>
      ) : null}
      {stageCounts && stageCounts.totalContacts > contacts.length ? (
        <p className="c3wa-desk-empty" role="status">
          Showing the latest {contacts.length} of {stageCounts.totalContacts}{" "}
          contacts.
        </p>
      ) : null}
      <section
        className="c3wa-pipeline-columns"
        aria-label="WhatsApp pipeline stages"
      >
        {notContactedColumn}
        {WHATSAPP_PIPELINE_STAGES.map((stage) => {
          const stageContacts = byStage.get(stage) ?? [];
          return (
            <section
              aria-labelledby={`pipeline-heading-${stage}`}
              className="c3wa-pipeline-column"
              data-stage={stage}
              key={stage}
              {...dropTargetHandlers(stage)}
            >
              <header>
                <h2 id={`pipeline-heading-${stage}`}>
                  {WHATSAPP_STAGE_LABELS[stage]}
                </h2>
                <span>{stageTotal(stage, stageContacts.length)}</span>
              </header>
              {stageContacts.length ? (
                <PipelineRevealList
                  itemKey={(contact) => contact.waId}
                  items={stageContacts}
                  resetKey={search}
                >
                  {renderPipelineCard}
                </PipelineRevealList>
              ) : (
                <p className="c3wa-pipeline-empty-stage">
                  No contacts here yet
                </p>
              )}
            </section>
          );
        })}
      </section>
      <div
        className="c3wa-pipeline-mobile-list"
        data-testid="outreach-pipeline-mobile-list"
      >
        {notContactedSupported ? (
          <details
            className="c3wa-pipeline-mobile-stage"
            data-stage="not_contacted"
            open={(notContactedCount ?? 0) > 0}
          >
            <summary>
              <span>Not contacted</span>
              <b>{notContactedCount ?? "…"}</b>
            </summary>
            {notContactedQuery.isError ? (
              <p className="c3wa-pipeline-empty-stage" role="alert">
                Could not load leads. {notContactedErrorMessage}
              </p>
            ) : notContactedLeads.length ? (
              notContactedLeads.map(renderNotContactedCard)
            ) : (
              <p className="c3wa-pipeline-empty-stage">
                {notContactedQuery.isPending
                  ? "Loading leads…"
                  : "No leads to contact"}
              </p>
            )}
            {notContactedQuery.hasNextPage ? (
              <Button
                className="c3wa-not-contacted-load-more"
                disabled={notContactedQuery.isFetchingNextPage}
                onClick={() => void notContactedQuery.fetchNextPage()}
                size="sm"
                type="button"
                variant="outline"
              >
                {notContactedQuery.isFetchingNextPage
                  ? "Loading more…"
                  : "Load 50 more"}
              </Button>
            ) : null}
          </details>
        ) : null}
        {WHATSAPP_PIPELINE_STAGES.map((stage) => {
          const stageContacts = byStage.get(stage) ?? [];
          return (
            <details
              className="c3wa-pipeline-mobile-stage"
              key={stage}
              open={stageContacts.length > 0}
            >
              <summary>
                <span>{WHATSAPP_STAGE_LABELS[stage]}</span>
                <b>{stageTotal(stage, stageContacts.length)}</b>
              </summary>
              <PipelineRevealList
                itemKey={(contact) => contact.waId}
                items={stageContacts}
                resetKey={search}
              >
                {renderPipelineCard}
              </PipelineRevealList>
            </details>
          );
        })}
      </div>
      <div className="c3wa-pipeline-closed-piles">
        {collapsedStages.map((stage) => {
          const stageContacts = eligible.filter(
            (contact) => contact.stage === stage,
          );
          return (
            <details key={stage}>
              <summary>
                {WHATSAPP_STAGE_LABELS[stage]}{" "}
                <span>{stageTotal(stage, stageContacts.length)}</span>
              </summary>
              <PipelineRevealList
                itemKey={(contact) => contact.waId}
                items={stageContacts}
                resetKey={search}
              >
                {(contact) => (
                  <PipelineCard
                    assigneeName={assigneeNameFor(contact.callBrief)}
                    canApprove={false}
                    canEdit={canEdit && stage === "no_thanks"}
                    contact={contact}
                    designerName={null}
                    customerStep={null}
                    hasDraft={draftIds.has(contact.waId)}
                    identity={identityOf(contact, business.records)}
                    onEditCallBrief={stableEditCallBrief}
                    onMove={stableMove}
                    onOpenChat={stableOpenChat}
                    onOpenLead={stableOpenLead}
                    onRedoDesign={stableRedoDesign}
                  />
                )}
              </PipelineRevealList>
            </details>
          );
        })}
      </div>
      <WhatsAppCallBriefDialog
        onClose={() => setCallBriefTarget(null)}
        target={callBriefTarget}
      />
      <WhatsAppDesignBriefDialog
        onClose={() => setDesignTarget(null)}
        target={designTarget}
      />
    </main>
  );
}
