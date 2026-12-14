import { t } from "@signal-story/i18n";
import type {
  LeadCounts,
  LeadDetailJson,
  LeadRowJson,
  LeadTab,
  PipelineStageName,
  WhatsappStatus,
} from "../api/pipelineTypes.ts";
import type { AddLeadDraft } from "../screens/AddLead.vm.ts";
import type { LeadVm } from "../screens/Lead.vm.ts";
import type {
  LeadRowAction,
  LeadRowVm,
  LeadsListVm,
} from "../screens/LeadsList.vm.ts";

// The relay's answers made into the screens' view models. Pure: no clock, no network. Every word that is not data comes
// from the screens-wiring strings (`admin.leads-wire.*`) or the screens' own.

/** The industry's name from its id, for the places that show one. The app passes the taxonomy's lookup; tests pass none. */
export type IndustryName = (id: string | null) => string | undefined;

/** Rows a page of the Leads list holds (the board draws eight). */
export const LEADS_PAGE_SIZE = 8;

/** The strong-fit line when the setting is not read (`discovery.strong_fit_min`'s default). */
export const STRONG_FIT_MIN = 85;

/** Two letters for the square avatar: the first letters of the first two words, or the first two letters of one word. */
export function initialsOf(name: string): string {
  const words = name.trim().split(/\s+/).filter(Boolean);
  const letters =
    words.length >= 2
      ? `${firstLetter(words[0])}${firstLetter(words[1])}`
      : [...(words[0] ?? "?")].slice(0, 2).join("");
  return letters.toUpperCase();
}

function firstLetter(word: string | undefined): string {
  return [...(word ?? "")][0] ?? "";
}

/** What happens next, in the board's own words, where a stage has one. The others show none. */
export function nextStepOf(stage: PipelineStageName): string | null {
  switch (stage) {
    case "offer_sent":
      return t("admin.leads-wire.next.offer_sent");
    case "said_build_it":
      return t("admin.leads-wire.next.said_build_it");
    default:
      return null;
  }
}

/**
 * The one button on a row, by the rule the board's eight rows follow: a paying lead opens its client, one in a list that
 * has not gone out opens that batch, an offer or preview that was sent opens the chat, and any other is reviewed.
 */
export function rowActionOf(row: LeadRowJson): LeadRowAction {
  if (row.stage === "paying") return "client";
  if (row.whatsapp === "inBatch") return "batch";
  if (
    (row.stage === "offerSent" || row.stage === "previewSent") &&
    (row.whatsapp === "replied" || row.whatsapp === "sent")
  ) {
    return "chat";
  }
  return "review";
}

export function leadRowVm(row: LeadRowJson, industry: IndustryName): LeadRowVm {
  const type = industry(row.industryId) ?? row.industryId ?? undefined;
  return {
    id: row.id,
    initials: initialsOf(row.name),
    name: row.name,
    location: [type, row.location].filter(Boolean).join(", "),
    ...(row.contactName ? { contactName: row.contactName } : {}),
    phone: row.phone ?? t("admin.leads-wire.none"),
    stage: row.stage,
    // The plan comes with the payment phase: until then no lead has one set.
    planMonth: null,
    whatsapp: row.whatsapp,
    nextStep: nextStepOf(row.pipelineStage),
    action: rowActionOf(row),
  };
}

/** Where the page sits in the list: the tab it shows, its position and which way it can go. */
export type LeadsPageState = {
  stage: LeadTab;
  /** Rows before this page: `pageIndex * LEADS_PAGE_SIZE`. */
  offset: number;
  hasPrevious: boolean;
  hasNext: boolean;
};

/** The Leads list screen's view model from one page, the counts and where the page sits. */
export function leadsListVm(
  rows: readonly LeadRowJson[],
  counts: LeadCounts,
  at: LeadsPageState,
  industry: IndustryName,
  needsAPerson?: number,
): LeadsListVm {
  return {
    stage: at.stage,
    stageCounts: counts,
    search: "",
    filters: {},
    ...(needsAPerson ? { needsAPerson } : {}),
    rows: rows.map((row) => leadRowVm(row, industry)),
    page: {
      from: rows.length === 0 ? 0 : at.offset + 1,
      to: at.offset + rows.length,
      // The tab's own figure: the counts the server gave add up to it.
      total: counts[at.stage],
      hasPrevious: at.hasPrevious,
      hasNext: at.hasNext,
    },
  };
}

/** An empty set of counts, for a page whose counts have not arrived. */
export const NO_COUNTS: LeadCounts = {
  all: 0,
  notContacted: 0,
  offerSent: 0,
  saidBuildIt: 0,
  previewSent: 0,
  withEntrepreneur: 0,
  paying: 0,
  lost: 0,
};

// ---- one lead --------------------------------------------------------------------------------------------------

/**
 * The fit signals this page has words for, keyed in the leads-wire fragment (`fitSignal.<id>`). The ids are the
 * server's scoring signals (buzz_core::ss::fit::Signal); a signal the page does not know keeps the relay's label.
 */
const KNOWN_SIGNALS: ReadonlySet<string> = new Set([
  "no_website",
  "site_down",
  "no_https",
  "not_mobile_friendly",
  "no_online_booking",
  "no_whatsapp_link",
  "has_whatsapp_link",
  "running_ads",
  "stale_site",
  "site_builder",
  "incumbent_builder",
  "social_links",
  "public_email",
]);

function signalWords(id: string): string {
  return t(`admin.leads-wire.fitSignal.${id}`);
}

/** The words of the fit signals the lead holds: strings or `{ signal | label }` objects; anything else is skipped. */
export function signalTags(signals: unknown): string[] {
  if (!Array.isArray(signals)) return [];
  const tags: string[] = [];
  for (const item of signals) {
    let tag: string | undefined;
    if (typeof item === "string") {
      tag = KNOWN_SIGNALS.has(item) ? signalWords(item) : item;
    } else if (item && typeof item === "object") {
      const entry = item as Record<string, unknown>;
      const label = entry.label;
      const id = entry.signal ?? entry.id ?? entry.kind;
      if (typeof id === "string" && KNOWN_SIGNALS.has(id)) tag = signalWords(id);
      else if (typeof label === "string") tag = label;
    }
    if (tag && !tags.includes(tag)) tags.push(tag);
  }
  return tags;
}

/** "4.6" from 460 hundredths. */
function ratingText(hundredths: number): string {
  return (Math.round(hundredths / 10) / 10).toFixed(1);
}

function stageWords(stage: PipelineStageName): string {
  return t(`admin.leads-wire.stage.${stage}`);
}

/** One line of the lead's history, in the board's words for the stage it entered. */
function timelineText(
  entry: LeadDetailJson["stageHistory"][number],
  lead: LeadDetailJson,
  latest: boolean,
): string {
  if (entry.to === "lost") {
    return latest && lead.lostReason
      ? t("admin.leads-wire.timeline.lostWithReason", {
          reason: lead.lostReason,
        })
      : t("admin.leads-wire.timeline.lost");
  }
  if (entry.to === "not_contacted") {
    return entry.evidenceKind === "manual"
      ? t("admin.leads-wire.timeline.not_contacted_manual")
      : t("admin.leads-wire.timeline.not_contacted");
  }
  return t(`admin.leads-wire.timeline.${entry.to}`);
}

/** The reasons the Mark as lost confirm offers, in the board's order. */
export function lostReasons(): string[] {
  return [
    "notInterested",
    "alreadyHasSite",
    "tooExpensive",
    "noLongerTrading",
    "wrongNumber",
    "other",
  ].map((id) => t(`admin.leads-wire.lostReasons.${id}`));
}

export function leadVm(
  lead: LeadDetailJson,
  now: Date,
  industry: IndustryName,
  strongMin: number = STRONG_FIT_MIN,
  needsCount?: number,
): LeadVm {
  const score = lead.fit.score ?? 0;
  const type = industry(lead.industryId) ?? lead.industryId ?? undefined;
  const tags = [
    ...(type ? [type] : []),
    ...signalTags(lead.fit.signals),
    ...(lead.fit.reviewCount
      ? [t("admin.leads-wire.fit.reviews", { count: lead.fit.reviewCount })]
      : []),
    ...(lead.whatsapp ? [t("admin.leads-wire.fit.onWhatsapp")] : []),
  ];
  const none = t("admin.leads-wire.none");
  const whatsapp: WhatsappStatus | "none" = lead.whatsapp ?? "none";
  // The history is the stage events, oldest first; the screen puts the newest first.
  const history = [...lead.stageHistory].sort((a, b) =>
    a.at < b.at ? -1 : a.at > b.at ? 1 : 0,
  );
  const timeline = history.map((entry, index) => ({
    at: entry.at,
    text: timelineText(entry, lead, index === history.length - 1),
  }));
  return {
    id: lead.id,
    name: lead.name,
    now: now.toISOString(),
    ...(needsCount ? { navCounts: { needs: needsCount } } : {}),
    stage: stageWords(lead.pipelineStage),
    fit: {
      score,
      label:
        score >= strongMin
          ? t("admin.leads-wire.fit.strong")
          : t("admin.leads-wire.fit.possible"),
      tags,
      onlineToday: lead.website ?? t("admin.leads-wire.fit.websiteNone"),
      rating:
        lead.fit.ratingHundredths !== null && lead.fit.reviewCount !== null
          ? t("admin.leads-wire.fit.rating", {
              rating: ratingText(lead.fit.ratingHundredths),
              count: lead.fit.reviewCount,
            })
          : t("admin.leads-wire.fit.ratingNone"),
      preview: t("admin.leads-wire.fit.previewNone"),
    },
    timeline,
    whatsapp: {
      status: t(`admin.leads-wire.whatsapp.${whatsapp}`),
      number: lead.phone ?? none,
      firstMessage: none,
      replyWindow: none,
    },
    plan: t("admin.leads-wire.plan"),
    nextStep: nextStepOf(lead.pipelineStage) ?? none,
    contact: {
      owner: lead.contactName ?? none,
      website: lead.website,
      address: lead.location ?? none,
    },
    source: {
      foundOn: t(`admin.leads-wire.found.${lead.source ?? "scout"}`),
      campaign: lead.campaign?.name ?? none,
      foundAt: lead.foundAt ?? lead.stageChangedAt,
    },
    lostReasons: lostReasons(),
  };
}

// ---- adding a lead ---------------------------------------------------------------------------------------------

export const EMPTY_DRAFT: AddLeadDraft = {
  businessName: "",
  contactName: "",
  whatsapp: "",
  email: "",
  website: "",
  industry: "",
  location: "",
};

/** The body of `POST /api/ss/leads` from the form: trimmed, and the optional fields left out when empty. */
export function addLeadBody(draft: AddLeadDraft) {
  const trimmed = (value: string) => value.trim();
  const email = trimmed(draft.email);
  const website = trimmed(draft.website);
  return {
    name: trimmed(draft.businessName),
    contactName: trimmed(draft.contactName),
    waNumber: trimmed(draft.whatsapp),
    ...(email ? { email } : {}),
    ...(website ? { website } : {}),
    industry: trimmed(draft.industry),
    location: trimmed(draft.location),
  };
}

/** The words for a refusal of the add, by the server's code. Unknown codes get the general line. */
export function addFailureText(
  code: string | undefined,
  status?: number,
): string {
  if (status === 403) return t("admin.leads-wire.add.forbidden");
  const known = [
    "invalid_number",
    "invalid_email",
    "invalid_website",
    "name_required",
    "contact_name_required",
    "industry_required",
    "location_required",
  ];
  return code && known.includes(code)
    ? t(`admin.leads-wire.add.${code}`)
    : t("admin.leads-wire.add.failed");
}

/** The pipeline stage names a lead can be in, for a caller that needs the list. */
export const STAGE_NAMES: readonly PipelineStageName[] = [
  "not_contacted",
  "offer_sent",
  "said_build_it",
  "preview_sent",
  "opened_not_paying",
  "paying",
  "lost",
];
