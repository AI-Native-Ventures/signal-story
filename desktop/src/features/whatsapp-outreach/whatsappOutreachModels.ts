import {
  parseWhatsAppCallBrief,
  type WhatsAppCallBrief,
} from "./whatsappCallBrief";
import {
  parseWhatsAppNumbers,
  parseWhatsAppQuality,
  type WhatsAppNumber,
  type WhatsAppTemplateNumberStatus,
} from "./whatsappNumbers";
import {
  parseWhatsAppDesignBrief,
  type WhatsAppDesignBrief,
} from "./whatsappDesignBrief";
import { WHATSAPP_STAGES, type WhatsAppStage } from "./whatsappStageNames";

export type { WhatsAppStage };
export type WhatsAppQuality = "green" | "yellow" | "red";
export type WhatsAppLeadStatus =
  | "not-contacted"
  | "in-batch"
  | "sent"
  | "replied"
  | "opted-out";
/** The queue summary an older relay already returns with a contact view. */
export type WhatsAppOutreachStatus =
  | "none"
  | "waiting_for_approval"
  | "queued"
  | "sent"
  | "replied"
  | "opted_out";
export type WhatsAppDirection = "in" | "out";
export type WhatsAppOutboundState = "sent" | "delivered" | "read" | "failed";
export type WhatsAppMessageKind =
  | "text"
  | "template"
  | "media"
  | "button"
  | "other";
export type WhatsAppMessageState =
  | "draft"
  | "rejected"
  | "queued"
  | "sending"
  | "sent"
  | "delivered"
  | "read"
  | "failed"
  | "unconfirmed";
export type WhatsAppBatchStatus =
  | "pending"
  | "approved"
  | "rejected"
  | "completed";

export type WhatsAppIssue = Readonly<{
  code: string;
  message: string;
  at: string;
}>;

/** Optional account-level recovery data. Relays before send health simply omit it. */
export type WhatsAppSendHealth = Readonly<{
  code: string;
  message: string;
  banner: string;
  fixSteps: readonly string[];
  fixUrl: string | null;
  at: string | null;
  paused: boolean;
  resumeRequestedAt: string | null;
  waitingCount: number;
}>;

/** Optional aggregate that makes recipient engagement limits visible without pausing sends. */
export type WhatsAppHealthSummary = Readonly<{
  notDeliveredByMeta: number;
}>;

/** A documented recipient-level Meta delivery refusal, currently error 131049 only. */
export type WhatsAppDeliveryFailure = Readonly<{
  code: "131049";
  summary: string;
  retryAfter: string | null;
  canRetryLater: boolean;
}>;

export type WhatsAppTemplateButton = Readonly<{
  type: string;
  text: string;
}>;

export type WhatsAppTemplate = Readonly<{
  title: string;
  name: string;
  proposedTitle: string | null;
  titleCustom: boolean;
  language: string;
  category: string;
  status: string;
  body: string;
  slots: number;
  buttons: readonly WhatsAppTemplateButton[];
  /**
   * Its status on each number. Present on the merged list of a relay with several numbers;
   * `null` from an older relay and on a list already read for one number.
   */
  numbers: readonly WhatsAppTemplateNumberStatus[] | null;
}>;

/** This view model intentionally contains no credential fields. */
export type WhatsAppStatus = Readonly<{
  connected: boolean;
  connectionId: string | null;
  displayPhoneNumber: string | null;
  verifiedName: string | null;
  quality: WhatsAppQuality | null;
  phoneStatus: string | null;
  dailyNewChatCap: number;
  newChatsSentToday: number;
  /** Eligible historic account-level failures, absent from relays before retry recovery. */
  accountRetryCount: number;
  /** Absent from relays before account send health. */
  sendHealth: WhatsAppSendHealth | null;
  /** Absent from relays before recipient delivery health. */
  healthSummary: WhatsAppHealthSummary;
  sendingPaused: boolean;
  pauseReason: string | null;
  /** Additive owner-controlled pause state. Older relays omit these fields. */
  ownerPaused: boolean;
  ownerPausedBy: string | null;
  ownerPausedAt: string | null;
  issues: readonly WhatsAppIssue[];
  outreachChannelId: string | null;
  templatesSyncedAt: string | null;
  templates: readonly WhatsAppTemplate[];
  webhookUrl: string | null;
  /** Every number of the company. One synthesised entry on a relay that sends none. */
  numbers: readonly WhatsAppNumber[];
  /** False when `numbers` was read from the singletons because the relay sent none. */
  numbersReported: boolean;
}>;

export type WhatsAppContact = Readonly<{
  waId: string;
  e164: string;
  displayName: string | null;
  profileName: string | null;
  businessName: string | null;
  website: string | null;
  label: string | null;
  leadId: string | null;
  ownerPubkey: string | null;
  threadRootEventId: string | null;
  lastInboundAt: string | null;
  lastContactedAt: string | null;
  lastOutboundState: WhatsAppOutboundState | null;
  lastFailureSummary: string | null;
  /** Additive details for a per-contact Meta delivery limit. */
  deliveryFailure: WhatsAppDeliveryFailure | null;
  lastReplyAt: string | null;
  stage: WhatsAppStage;
  stageSetBy: "auto" | string | null;
  stageChangedAt: string | null;
  callBrief: WhatsAppCallBrief | null;
  /** The design flow of this lead; `null` when it never entered the flow. */
  designBrief: WhatsAppDesignBrief | null;
  /** Batch note or direct queue label while this contact is queued. */
  queuedFrom: string | null;
  /** Additive relay queue state used as a compatibility fallback for older relays. */
  outreachStatus: WhatsAppOutreachStatus | null;
  /** Additive outbound history flag used for the awaiting-reply view. */
  hasSentOutbound: boolean;
  windowOpen: boolean;
  windowClosesAt: string | null;
  optedOut: boolean;
  paused: boolean;
  pauseReason: string | null;
  unanswered: boolean;
  awaitingApproval: boolean;
  /** Additive business-wide outreach stop. Older relays omit it. */
  businessOutreachStopped: boolean;
  /** Plain reason for the additive business-wide outreach stop. */
  businessStopReason: string | null;
  /** The number this contact talks to. Absent from relays before several numbers. */
  numberId: string | null;
  /** That number as people read it, for "Message {name} from {number}". */
  fromNumber: string | null;
}>;

/** One active Outreach-list business that is ready for its first WhatsApp contact. */
export type WhatsAppNotContactedLead = Readonly<{
  leadId: string;
  businessName: string;
  phone: string;
  website: string | null;
  logoUrl: string | null;
  placePhotoUrl: string | null;
  listNames: readonly string[];
  otherListCount: number;
}>;

/** A relay page; `supported: false` is synthesized only for relays predating the query. */
export type WhatsAppNotContactedPage = Readonly<{
  supported: boolean;
  notContacted: number;
  leads: readonly WhatsAppNotContactedLead[];
  nextCursor: string | null;
}>;

export type WhatsAppMediaType =
  | "image"
  | "video"
  | "audio"
  | "voice"
  | "document"
  | "sticker"
  | "location"
  | "contacts";

/** `none` is a location or contact card: there is nothing to download. */
export type WhatsAppMediaState =
  | "stored"
  | "pending"
  | "failed"
  | "gone"
  | "none";

export type WhatsAppMediaContactCard = Readonly<{
  name: string | null;
  phones: readonly string[];
}>;

/** The picture, sticker, voice note, file, location or contact card of a message. */
export type WhatsAppMedia = Readonly<{
  type: WhatsAppMediaType;
  state: WhatsAppMediaState;
  /** Relay media URL, set once the file is stored. */
  url: string | null;
  mime: string | null;
  size: number | null;
  /** The relay kept the exact bytes as a download (it could not check them as media). */
  opaque: boolean;
  caption: string | null;
  filename: string | null;
  animated: boolean;
  /** Short reason code when the download stopped (`too_large`, `not_found`, ...). */
  error: string | null;
  canRetry: boolean;
  description: string;
  latitude: number | null;
  longitude: number | null;
  name: string | null;
  address: string | null;
  contacts: readonly WhatsAppMediaContactCard[];
}>;

export type WhatsAppMessage = Readonly<{
  id: string;
  waId: string;
  direction: WhatsAppDirection;
  kind: WhatsAppMessageKind;
  text: string;
  templateName: string | null;
  state: WhatsAppMessageState | null;
  errorCode: string | null;
  errorText: string | null;
  /** Plain owner-facing explanation from the relay's Meta error-code table. */
  failureSummary: string | null;
  /** `account` retries the failed account queue; `temporary` retries only this row. */
  retryScope: "account" | "temporary" | null;
  /** False for unknown, contact-specific and delivery-confirmed failures. */
  canRetry: boolean;
  /** True only for the delayed per-contact retry flow (Meta error 131049). */
  canRetryLater: boolean;
  eventId: string | null;
  senderPubkey: string | null;
  createdAt: string;
  sendsAt?: string | null;
  /** Present on a message that carries media. Absent from older relays. */
  media?: WhatsAppMedia | null;
}>;

export type WhatsAppThread = Readonly<{
  contact: WhatsAppContact;
  messages: readonly WhatsAppMessage[];
}>;

export type WhatsAppBatchCounts = Readonly<{
  total: number;
  ready: number;
  sent: number;
  failed: number;
  dropped: number;
}>;

export type WhatsAppBatchSummary = Readonly<{
  batchId: string;
  status: WhatsAppBatchStatus;
  createdBy: string;
  template: string;
  language: string;
  rows: WhatsAppBatchCounts;
  createdAt: string;
}>;

export type WhatsAppBatchRow = Readonly<{
  idx: number;
  to: string;
  leadId: string | null;
  params: readonly string[];
  preview: string;
  state: string;
  skipReason: string | null;
  sendsAt?: string | null;
}>;

export type WhatsAppBatchDetail = Readonly<{
  batchId: string;
  status: WhatsAppBatchStatus;
  createdBy: string;
  template: string;
  language: string;
  note: string | null;
  materialLinks: readonly string[];
  decidedBy: string | null;
  decidedAt: string | null;
  createdAt: string;
  rows: readonly WhatsAppBatchRow[];
  counts: WhatsAppBatchCounts;
  /** Optional future relay field for an exact worker schedule estimate. */
  nextSendAt?: string | null;
}>;

export type WhatsAppDraft = WhatsAppMessage &
  Readonly<{
    to: string;
    params: readonly string[];
  }>;

function record(value: unknown, label: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error(`The relay returned an unreadable WhatsApp ${label}.`);
  }
  return value as Record<string, unknown>;
}

function stringValue(value: unknown, label: string): string {
  if (typeof value !== "string") {
    throw new Error(`The relay returned an invalid WhatsApp ${label}.`);
  }
  return value;
}

function nullableString(value: unknown, label: string): string | null {
  if (value === null || value === undefined) return null;
  return stringValue(value, label);
}

function finiteInteger(value: unknown, label: string): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new Error(`The relay returned an invalid WhatsApp ${label}.`);
  }
  return Math.floor(value);
}

function booleanValue(value: unknown, label: string): boolean {
  if (typeof value !== "boolean") {
    throw new Error(`The relay returned an invalid WhatsApp ${label}.`);
  }
  return value;
}

function optionalRecord(value: unknown): Record<string, unknown> | null {
  return typeof value === "object" && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

/** Unknown or unrated is `null`, never an error (Meta sends UNKNOWN for a new number). */
const parseQuality = parseWhatsAppQuality;

function parseOutboundState(value: unknown): WhatsAppOutboundState | null {
  if (value === null || value === undefined) return null;
  if (
    value === "sent" ||
    value === "delivered" ||
    value === "read" ||
    value === "failed"
  ) {
    return value;
  }
  throw new Error("The relay returned an invalid WhatsApp outbound state.");
}

function parseTemplateButton(value: unknown): WhatsAppTemplateButton {
  const button = record(value, "template button");
  return {
    type: typeof button.type === "string" ? button.type : "QUICK_REPLY",
    text: stringValue(button.text, "template button text"),
  };
}

function parseTemplateNumbers(
  value: unknown,
): readonly WhatsAppTemplateNumberStatus[] | null {
  if (!Array.isArray(value)) return null;
  return value.flatMap((entry) => {
    const item = optionalRecord(entry);
    return item &&
      typeof item.connectionId === "string" &&
      typeof item.status === "string"
      ? [{ connectionId: item.connectionId, status: item.status }]
      : [];
  });
}

export function parseWhatsAppTemplate(value: unknown): WhatsAppTemplate {
  const template = record(value, "template");
  const buttons = Array.isArray(template.buttons) ? template.buttons : [];
  return {
    title: stringValue(template.title, "template title"),
    name: stringValue(template.name, "template name"),
    proposedTitle: nullableString(template.proposedTitle, "proposed title"),
    titleCustom: booleanValue(template.titleCustom, "custom-title flag"),
    language: stringValue(template.language, "template language"),
    category: stringValue(template.category, "template category"),
    status: stringValue(template.status, "template status"),
    body: stringValue(template.body, "template body"),
    slots: Math.max(0, finiteInteger(template.slots, "template slot count")),
    buttons: buttons.map(parseTemplateButton),
    numbers: parseTemplateNumbers(template.numbers),
  };
}

export function parseWhatsAppStatus(value: unknown): WhatsAppStatus {
  const status = record(value, "status");
  const issues = Array.isArray(status.issues) ? status.issues : [];
  const templates = Array.isArray(status.templates) ? status.templates : [];
  const connected = booleanValue(status.connected, "connected flag");
  const connectionId = nullableString(status.connectionId, "connection id");
  const displayPhoneNumber = nullableString(
    status.displayPhoneNumber,
    "display phone number",
  );
  const verifiedName = nullableString(status.verifiedName, "verified name");
  const quality = parseQuality(status.quality);
  const phoneStatus = nullableString(status.phoneStatus, "phone status");
  const newChatsSentToday = Math.max(
    0,
    finiteInteger(status.newChatsSentToday, "new-chat count"),
  );
  const sendingPaused = booleanValue(
    status.sendingPaused,
    "sending-paused flag",
  );
  const pauseReason = nullableString(status.pauseReason, "pause reason");
  const ownerPaused =
    status.ownerPaused === undefined
      ? false
      : booleanValue(status.ownerPaused, "owner-paused flag");
  const { numbers, reported } = parseWhatsAppNumbers(status.numbers, {
    connected,
    connectionId,
    displayPhoneNumber,
    verifiedName,
    quality,
    phoneStatus,
    newChatsSentToday,
    sendingPaused,
    ownerPaused,
    pauseReason,
  });
  return {
    connected,
    connectionId,
    displayPhoneNumber,
    verifiedName,
    quality,
    phoneStatus,
    dailyNewChatCap: Math.min(
      1000,
      Math.max(0, finiteInteger(status.dailyNewChatCap, "daily new-chat cap")),
    ),
    newChatsSentToday,
    accountRetryCount:
      status.accountRetryCount === undefined
        ? 0
        : Math.max(
            0,
            finiteInteger(status.accountRetryCount, "account retry count"),
          ),
    sendHealth: parseSendHealth(status.sendHealth),
    healthSummary: parseHealthSummary(status.healthSummary),
    sendingPaused,
    pauseReason,
    ownerPaused,
    ownerPausedBy: nullableString(status.ownerPausedBy, "owner-pause actor"),
    ownerPausedAt: nullableString(status.ownerPausedAt, "owner-pause time"),
    issues: issues.map((value) => {
      const issue = record(value, "issue");
      return {
        code: stringValue(issue.code, "issue code"),
        message: stringValue(issue.message, "issue message"),
        at: stringValue(issue.at, "issue time"),
      };
    }),
    outreachChannelId: nullableString(
      status.outreachChannelId,
      "Outreach channel id",
    ),
    templatesSyncedAt: nullableString(
      status.templatesSyncedAt,
      "template sync time",
    ),
    templates: templates.map(parseWhatsAppTemplate),
    webhookUrl: nullableString(status.webhookUrl, "webhook URL"),
    numbers,
    numbersReported: reported,
  };
}

function parseSendHealth(value: unknown): WhatsAppSendHealth | null {
  const health = optionalRecord(value);
  if (!health) return null;
  const code = optionalText(health.code);
  const message = optionalText(health.message);
  const banner = optionalText(health.banner);
  if (!code || !message || !banner) return null;
  return {
    code,
    message,
    banner,
    fixSteps: Array.isArray(health.fixSteps)
      ? health.fixSteps.filter(
          (step): step is string =>
            typeof step === "string" && Boolean(step.trim()),
        )
      : [],
    fixUrl: optionalText(health.fixUrl),
    at: optionalText(health.at),
    paused: health.paused === true,
    resumeRequestedAt: optionalText(health.resumeRequestedAt),
    waitingCount:
      typeof health.waitingCount === "number" &&
      Number.isFinite(health.waitingCount)
        ? Math.max(0, Math.floor(health.waitingCount))
        : 0,
  };
}

function parseHealthSummary(value: unknown): WhatsAppHealthSummary {
  const summary = optionalRecord(value);
  const count = summary?.notDeliveredByMeta;
  return {
    notDeliveredByMeta:
      typeof count === "number" && Number.isFinite(count)
        ? Math.max(0, Math.floor(count))
        : 0,
  };
}

function parseDeliveryFailure(value: unknown): WhatsAppDeliveryFailure | null {
  const failure = optionalRecord(value);
  if (failure?.code !== "131049") return null;
  const summary = optionalText(failure.summary);
  if (!summary) return null;
  return {
    code: "131049",
    summary,
    retryAfter: optionalText(failure.retryAfter),
    canRetryLater: failure.canRetryLater === true,
  };
}

/**
 * True stage counts over every contact of the community, from the relay's `counts: true`
 * contacts answer. A stage the relay does not list has no contacts.
 */
export type WhatsAppStageCounts = Readonly<{
  stageCounts: Readonly<Partial<Record<WhatsAppStage, number>>>;
  /** Contacts in stage `none` whose latest outbound message failed. */
  failedNotContacted: number;
  totalContacts: number;
  /** The community has more contacts than the relay counts, so every number is a floor. */
  countsTruncated: boolean;
}>;

function nonNegativeInteger(value: unknown, label: string): number {
  if (typeof value !== "number" || !Number.isInteger(value) || value < 0) {
    throw new Error(`The relay returned an invalid WhatsApp ${label}.`);
  }
  return value;
}

/**
 * Reads the count fields of a `contacts` answer. Returns `null` when the relay sent no
 * `stageCounts` (an older relay that does not count); throws when it sent them malformed.
 */
export function parseWhatsAppStageCounts(
  value: unknown,
): WhatsAppStageCounts | null {
  const response = record(value, "contact counts");
  if (response.stageCounts === undefined) return null;
  const rawCounts = record(response.stageCounts, "stage counts");
  const stageCounts: Partial<Record<WhatsAppStage, number>> = {};
  for (const [stage, count] of Object.entries(rawCounts)) {
    // An unfamiliar future stage is ignored, as a contact in one reads `none`.
    if (!WHATSAPP_STAGES.has(stage as WhatsAppStage)) continue;
    stageCounts[stage as WhatsAppStage] = nonNegativeInteger(
      count,
      `${stage} count`,
    );
  }
  return {
    stageCounts,
    failedNotContacted: nonNegativeInteger(
      response.failedNotContacted,
      "failed-not-contacted count",
    ),
    totalContacts: nonNegativeInteger(
      response.totalContacts,
      "total contact count",
    ),
    countsTruncated: booleanValue(
      response.countsTruncated,
      "contact counts truncation flag",
    ),
  };
}

/** Parses one bounded page from the relay-owned Not contacted read model. */
export function parseWhatsAppNotContactedPage(
  value: unknown,
): WhatsAppNotContactedPage {
  const response = record(value, "not-contacted page");
  if (!Array.isArray(response.leads)) {
    throw new Error(
      "The WhatsApp relay returned an invalid not-contacted page.",
    );
  }
  const leads = response.leads.map((value) => {
    const lead = record(value, "not-contacted lead");
    if (!Array.isArray(lead.listNames)) {
      throw new Error("The WhatsApp relay returned invalid Outreach lists.");
    }
    return {
      leadId: stringValue(lead.leadId, "not-contacted lead id"),
      businessName: stringValue(
        lead.businessName,
        "not-contacted business name",
      ),
      phone: stringValue(lead.phone, "not-contacted phone number"),
      website: nullableString(lead.website, "not-contacted business website"),
      logoUrl: nullableString(lead.logoUrl, "not-contacted logo URL"),
      placePhotoUrl: nullableString(
        lead.placePhotoUrl,
        "not-contacted place photo URL",
      ),
      listNames: lead.listNames.map((name) =>
        stringValue(name, "not-contacted list name"),
      ),
      otherListCount: nonNegativeInteger(
        lead.otherListCount,
        "not-contacted additional list count",
      ),
    };
  });
  const nextCursor = nullableString(
    response.nextCursor,
    "not-contacted cursor",
  );
  if (nextCursor !== null && !/^\d{8,15}$/u.test(nextCursor)) {
    throw new Error(
      "The WhatsApp relay returned an invalid not-contacted cursor.",
    );
  }
  return {
    supported: true,
    notContacted: nonNegativeInteger(
      response.notContacted,
      "not-contacted count",
    ),
    leads,
    nextCursor,
  };
}

export function parseWhatsAppContact(value: unknown): WhatsAppContact {
  const contact = record(value, "contact");
  const rawStage = typeof contact.stage === "string" ? contact.stage : "none";
  const allowedStages = WHATSAPP_STAGES;
  const allowedOutreachStatuses = new Set<WhatsAppOutreachStatus>([
    "none",
    "waiting_for_approval",
    "queued",
    "sent",
    "replied",
    "opted_out",
  ]);
  const outreachStatus =
    typeof contact.outreachStatus === "string" &&
    allowedOutreachStatuses.has(
      contact.outreachStatus as WhatsAppOutreachStatus,
    )
      ? (contact.outreachStatus as WhatsAppOutreachStatus)
      : null;
  // `outreachStatus` predates the stage field. Keep a desktop release compatible with an older
  // relay that only identifies approved, unsent work there. An unfamiliar future stage falls
  // back to `none` rather than rejecting the complete contact view.
  const stage = allowedStages.has(rawStage as WhatsAppStage)
    ? (rawStage as WhatsAppStage)
    : outreachStatus === "queued"
      ? "queued"
      : "none";
  const resolvedStage =
    stage === "none" && outreachStatus === "queued" ? "queued" : stage;
  const stageSetBy = contact.stageSetBy;
  if (
    stageSetBy !== null &&
    stageSetBy !== undefined &&
    stageSetBy !== "auto" &&
    (typeof stageSetBy !== "string" || !/^[0-9a-f]{64}$/iu.test(stageSetBy))
  ) {
    throw new Error("The relay returned an invalid WhatsApp stage author.");
  }
  return {
    waId: stringValue(contact.waId, "WhatsApp id"),
    e164: stringValue(contact.e164, "contact phone number"),
    displayName: nullableString(contact.displayName, "contact name"),
    profileName: nullableString(contact.profileName, "WhatsApp profile name"),
    businessName: nullableString(contact.businessName, "business name"),
    website: nullableString(contact.website, "business website"),
    label: nullableString(contact.label, "contact label"),
    leadId: nullableString(contact.leadId, "lead id"),
    ownerPubkey: nullableString(contact.ownerPubkey, "owner pubkey"),
    threadRootEventId: nullableString(
      contact.threadRootEventId,
      "thread root id",
    ),
    lastInboundAt: nullableString(contact.lastInboundAt, "last inbound time"),
    lastContactedAt: nullableString(
      contact.lastContactedAt,
      "last contacted time",
    ),
    lastOutboundState: parseOutboundState(contact.lastOutboundState),
    lastFailureSummary: nullableString(
      contact.lastFailureSummary,
      "last failure summary",
    ),
    deliveryFailure: parseDeliveryFailure(contact.deliveryFailure),
    lastReplyAt: nullableString(contact.lastReplyAt, "last reply time"),
    stage: resolvedStage,
    stageSetBy: (stageSetBy as "auto" | string | null | undefined) ?? null,
    stageChangedAt: nullableString(
      contact.stageChangedAt,
      "stage changed time",
    ),
    callBrief: parseWhatsAppCallBrief(contact.callBrief),
    designBrief: parseWhatsAppDesignBrief(contact.designBrief),
    queuedFrom: nullableString(contact.queuedFrom, "queue source"),
    outreachStatus,
    hasSentOutbound: contact.hasSentOutbound === true,
    windowOpen: booleanValue(contact.windowOpen, "reply-window flag"),
    windowClosesAt: nullableString(
      contact.windowClosesAt,
      "reply-window close time",
    ),
    optedOut: booleanValue(contact.optedOut, "opt-out flag"),
    paused: booleanValue(contact.paused, "contact-paused flag"),
    pauseReason: nullableString(contact.pauseReason, "contact pause reason"),
    unanswered: booleanValue(contact.unanswered, "unanswered flag"),
    awaitingApproval: contact.awaitingApproval === true,
    businessOutreachStopped: contact.businessOutreachStopped === true,
    businessStopReason: nullableString(
      contact.businessStopReason,
      "business outreach stop reason",
    ),
    numberId: nullableString(contact.numberId, "contact number id"),
    fromNumber: nullableString(contact.fromNumber, "contact number"),
  };
}

const MESSAGE_DIRECTIONS = new Set<WhatsAppDirection>(["in", "out"]);
const MESSAGE_KINDS = new Set<WhatsAppMessageKind>([
  "text",
  "template",
  "media",
  "button",
  "other",
]);
const MESSAGE_STATES = new Set<WhatsAppMessageState>([
  "draft",
  "rejected",
  "queued",
  "sending",
  "sent",
  "delivered",
  "read",
  "failed",
  "unconfirmed",
]);

let hasLoggedUnknownWhatsAppMessageState = false;

/** Resets the unknown-message warning when the active community changes. */
export function resetWhatsAppUnknownMessageStateWarning(): void {
  hasLoggedUnknownWhatsAppMessageState = false;
}

function parseWhatsAppMessageState(
  value: unknown,
  direction: WhatsAppDirection,
): WhatsAppMessageState | null {
  const state = typeof value === "string" ? value : null;
  if (direction === "in" && state === "received") return "read";
  if (state !== null && MESSAGE_STATES.has(state as WhatsAppMessageState)) {
    return state as WhatsAppMessageState;
  }
  if (!hasLoggedUnknownWhatsAppMessageState) {
    hasLoggedUnknownWhatsAppMessageState = true;
    console.warn(
      "The relay returned an unknown WhatsApp message state; showing the message without a status.",
      state ?? typeof value,
    );
  }
  return null;
}

const MEDIA_TYPES = new Set<WhatsAppMediaType>([
  "image",
  "video",
  "audio",
  "voice",
  "document",
  "sticker",
  "location",
  "contacts",
]);
const MEDIA_STATES = new Set<WhatsAppMediaState>([
  "stored",
  "pending",
  "failed",
  "gone",
  "none",
]);

function optionalText(value: unknown): string | null {
  return typeof value === "string" && value.trim() ? value : null;
}

function optionalNumber(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

function parseRetryScope(value: unknown): "account" | "temporary" | null {
  if (value === "account" || value === "temporary") return value;
  return null;
}

/**
 * Read a message's media. Forgiving on purpose: a media record the app cannot read must never
 * hide the conversation, so it reads as `null` and the message shows its text.
 */
export function parseWhatsAppMedia(value: unknown): WhatsAppMedia | null {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    return null;
  }
  const media = value as Record<string, unknown>;
  const type = media.type;
  if (typeof type !== "string" || !MEDIA_TYPES.has(type as WhatsAppMediaType)) {
    return null;
  }
  const state =
    typeof media.state === "string" &&
    MEDIA_STATES.has(media.state as WhatsAppMediaState)
      ? (media.state as WhatsAppMediaState)
      : "failed";
  const contacts = Array.isArray(media.contacts)
    ? media.contacts.flatMap((card): WhatsAppMediaContactCard[] => {
        if (typeof card !== "object" || card === null) return [];
        const record = card as Record<string, unknown>;
        return [
          {
            name: optionalText(record.name),
            phones: Array.isArray(record.phones)
              ? record.phones.filter(
                  (phone): phone is string => typeof phone === "string",
                )
              : [],
          },
        ];
      })
    : [];
  return {
    type: type as WhatsAppMediaType,
    state,
    url: optionalText(media.url),
    mime: optionalText(media.mime),
    size: optionalNumber(media.size),
    opaque: media.opaque === true,
    caption: optionalText(media.caption),
    filename: optionalText(media.filename),
    animated: media.animated === true,
    error: optionalText(media.error),
    canRetry: media.canRetry === true,
    description: optionalText(media.description) ?? "",
    latitude: optionalNumber(media.latitude),
    longitude: optionalNumber(media.longitude),
    name: optionalText(media.name),
    address: optionalText(media.address),
    contacts,
  };
}

export function parseWhatsAppMessage(value: unknown): WhatsAppMessage {
  const message = record(value, "message");
  const direction = stringValue(message.direction, "message direction");
  const kind = stringValue(message.kind, "message kind");
  if (!MESSAGE_DIRECTIONS.has(direction as WhatsAppDirection)) {
    throw new Error(
      "The relay returned an invalid WhatsApp message direction.",
    );
  }
  // The relay stores "other" for a location, a contact card and any type WhatsApp does not
  // describe. A kind this build does not know yet is shown the same way, so one message can
  // never stop the whole chat from opening.
  const knownKind = MESSAGE_KINDS.has(kind as WhatsAppMessageKind)
    ? (kind as WhatsAppMessageKind)
    : "other";
  const state = parseWhatsAppMessageState(
    message.state,
    direction as WhatsAppDirection,
  );
  const retryScope = parseRetryScope(message.retryScope);
  return {
    id: stringValue(message.id, "message id"),
    waId: stringValue(message.waId, "message contact id"),
    direction: direction as WhatsAppDirection,
    kind: knownKind,
    text: stringValue(message.text, "message text"),
    templateName: nullableString(message.templateName, "message template name"),
    state,
    errorCode: nullableString(message.errorCode, "message error code"),
    errorText: nullableString(message.errorText, "message error text"),
    failureSummary: nullableString(
      message.failureSummary,
      "message failure summary",
    ),
    retryScope,
    canRetry: message.canRetry === true && retryScope !== null,
    canRetryLater:
      message.canRetryLater === true && message.errorCode === "131049",
    eventId: nullableString(message.eventId, "message event id"),
    senderPubkey: nullableString(message.senderPubkey, "message sender"),
    createdAt: stringValue(message.createdAt, "message time"),
    ...(message.sendsAt === undefined
      ? {}
      : { sendsAt: nullableString(message.sendsAt, "message send time") }),
    ...(message.media === undefined || message.media === null
      ? {}
      : { media: parseWhatsAppMedia(message.media) }),
  };
}

export function parseWhatsAppThread(value: unknown): WhatsAppThread {
  const thread = record(value, "thread");
  if (!Array.isArray(thread.messages)) {
    throw new Error(
      "The relay returned an invalid WhatsApp thread message list.",
    );
  }
  return {
    contact: parseWhatsAppContact(thread.contact),
    messages: thread.messages.map(parseWhatsAppMessage),
  };
}

function parseCounts(
  value: unknown,
  label = "batch counts",
): WhatsAppBatchCounts {
  const counts = record(value, label);
  return {
    total: Math.max(0, finiteInteger(counts.total, "batch total")),
    ready: Math.max(0, finiteInteger(counts.ready, "ready batch count")),
    sent: Math.max(0, finiteInteger(counts.sent, "sent batch count")),
    failed: Math.max(0, finiteInteger(counts.failed, "failed batch count")),
    dropped: Math.max(0, finiteInteger(counts.dropped, "dropped batch count")),
  };
}

function parseBatchStatus(value: unknown): WhatsAppBatchStatus {
  if (
    value === "pending" ||
    value === "approved" ||
    value === "rejected" ||
    value === "completed"
  ) {
    return value;
  }
  throw new Error("The relay returned an invalid WhatsApp batch status.");
}

export function parseWhatsAppBatchSummary(
  value: unknown,
): WhatsAppBatchSummary {
  const batch = record(value, "batch");
  return {
    batchId: stringValue(batch.batchId, "batch id"),
    status: parseBatchStatus(batch.status),
    createdBy: stringValue(batch.createdBy, "batch creator"),
    template: stringValue(batch.template, "batch template"),
    language: stringValue(batch.language, "batch language"),
    rows: parseCounts(batch.rows),
    createdAt: stringValue(batch.createdAt, "batch creation time"),
  };
}

export function parseWhatsAppBatchDetail(value: unknown): WhatsAppBatchDetail {
  const batch = record(value, "batch detail");
  if (!Array.isArray(batch.rows)) {
    throw new Error("The relay returned an invalid WhatsApp batch row list.");
  }
  const rows = batch.rows.map((value): WhatsAppBatchRow => {
    const row = record(value, "batch row");
    if (
      !Array.isArray(row.params) ||
      !row.params.every((item) => typeof item === "string")
    ) {
      throw new Error("The relay returned invalid WhatsApp batch parameters.");
    }
    return {
      idx: Math.max(0, finiteInteger(row.idx, "batch row index")),
      to: stringValue(row.to, "batch row phone number"),
      leadId: nullableString(row.leadId, "batch row lead id"),
      params: row.params,
      preview: stringValue(row.preview, "batch row preview"),
      state: stringValue(row.state, "batch row state"),
      skipReason: nullableString(row.skipReason, "batch row skip reason"),
      ...(row.sendsAt === undefined
        ? {}
        : { sendsAt: nullableString(row.sendsAt, "batch row send time") }),
    };
  });
  return {
    batchId: stringValue(batch.batchId, "batch id"),
    status: parseBatchStatus(batch.status),
    createdBy: stringValue(batch.createdBy, "batch creator"),
    template: stringValue(batch.template, "batch template"),
    language: stringValue(batch.language, "batch language"),
    note: nullableString(batch.note, "batch note"),
    materialLinks: Array.isArray(batch.materialLinks)
      ? batch.materialLinks.filter(
          (link): link is string => typeof link === "string",
        )
      : [],
    decidedBy: nullableString(batch.decidedBy, "batch approver"),
    decidedAt: nullableString(batch.decidedAt, "batch decision time"),
    createdAt: stringValue(batch.createdAt, "batch creation time"),
    rows,
    counts: parseCounts(batch.counts),
    nextSendAt: nullableString(batch.nextSendAt, "next-send time"),
  };
}

export function parseWhatsAppDraft(value: unknown): WhatsAppDraft {
  const draft = record(value, "draft");
  const message = parseWhatsAppMessage(draft);
  if (
    !Array.isArray(draft.params) ||
    !draft.params.every((item) => typeof item === "string")
  ) {
    throw new Error("The relay returned invalid WhatsApp draft parameters.");
  }
  return {
    ...message,
    to: stringValue(draft.to, "draft phone number"),
    params: draft.params,
  };
}

export function renderWhatsAppTemplate(
  body: string,
  params: readonly string[],
): string {
  return body.replace(/\{\{(\d+)\}\}/gu, (slot, rawNumber: string) => {
    const index = Number(rawNumber) - 1;
    return Number.isInteger(index) && index >= 0
      ? (params[index] ?? slot)
      : slot;
  });
}

export function whatsappTemplateDisplayTitle(
  template: WhatsAppTemplate,
): string {
  return template.title;
}

export function whatsappTemplateMetaName(
  template: WhatsAppTemplate,
  expanded: boolean,
): string | null {
  return expanded ? template.name : null;
}

// Pure display helpers live in their own file so this one stays under the size limit.
export {
  maskWhatsAppNumber,
  formatWhatsAppPhoneNumber,
  isWhatsAppPhoneLikeName,
  formatWhatsAppNumber,
  isWhatsAppReplyWindowOpen,
  getWhatsAppDailyCapProgress,
  whatsappLeadStatusLabel,
  whatsappDeliveryLabel,
  whatsappQueuedScheduleLabel,
  whatsappQualityLabel,
  contactWhatsAppStatus,
  whatsappMessageText,
  whatsappMessagePreview,
  whatsappLatestPreview,
} from "./whatsappOutreachDisplay";
