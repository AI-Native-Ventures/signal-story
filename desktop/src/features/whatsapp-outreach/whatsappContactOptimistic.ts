/**
 * What a contact looks like the moment a person changes it, before the relay has answered.
 * A drag, a form or a button shows its result at once from these functions; the relay's own
 * answer replaces it when the list is read again, and a refusal puts the old contact back.
 */
import { parseWhatsAppCallBrief } from "./whatsappCallBrief";
import { parseWhatsAppDesignBrief } from "./whatsappDesignBrief";
import { contactLoad, type WhatsAppContactLoad } from "./whatsappOutreachApi";
import type {
  WhatsAppContact,
  WhatsAppStage,
  WhatsAppStageCounts,
} from "./whatsappOutreachModels";
import { WHATSAPP_STAGES } from "./whatsappStageNames";

/** The change part of a contact update (event 47052), without its version and contact id. */
export type WhatsAppContactUpdate = Readonly<{
  stage?: WhatsAppStage;
  designBrief?: Readonly<{
    note: string | null;
    links: readonly string[];
    designer: string;
  }>;
  designApprove?: true;
  callBrief?: Readonly<{
    link?: string | null;
    note?: string | null;
    assignee?: string | null;
  }>;
}>;

/** Who and when, so a result can name the person and the time without a clock in the logic. */
export type OptimisticContext = Readonly<{
  selfPubkey: string | null;
  nowIso: string;
  nowSeconds: number;
}>;

/** The contact as the screen should show it right after `update`. A new object; the old one is untouched. */
export function applyContactUpdate(
  contact: WhatsAppContact,
  update: WhatsAppContactUpdate,
  context: OptimisticContext,
): WhatsAppContact {
  let next: WhatsAppContact = contact;
  if (update.stage && WHATSAPP_STAGES.has(update.stage)) {
    next = {
      ...next,
      stage: update.stage,
      stageSetBy: context.selfPubkey ?? next.stageSetBy,
      stageChangedAt: context.nowIso,
    };
  }
  if (update.designBrief) {
    // A new brief replaces the old one and starts the run again, as the relay does.
    next = {
      ...next,
      designBrief: parseWhatsAppDesignBrief({
        note: update.designBrief.note,
        links: update.designBrief.links,
        designer: update.designBrief.designer,
        requestedAt: context.nowSeconds,
        attempts: 0,
        hostAttempts: 0,
      }),
    };
  }
  if (update.designApprove && next.designBrief) {
    next = {
      ...next,
      designBrief: {
        ...next.designBrief,
        approvedAt: context.nowSeconds,
        approvedBy: context.selfPubkey,
        hostStartedAt: null,
        hostFailedReason: null,
      },
    };
  }
  if (update.callBrief) {
    const stored = next.callBrief;
    const change = update.callBrief;
    next = {
      ...next,
      callBrief: parseWhatsAppCallBrief({
        link: "link" in change ? change.link : stored?.link,
        note: "note" in change ? change.note : stored?.note,
        assigneePubkey:
          "assignee" in change ? change.assignee : stored?.assigneePubkey,
        updatedBy: context.selfPubkey,
        updatedAt: context.nowIso,
      }),
    };
  }
  return next;
}

/**
 * The contact list after one contact changed. Every other contact keeps its object, so a
 * screen that remembers work per contact only redoes the one that changed. Without that
 * contact in the list the list is returned as it is.
 */
export function replaceContact(
  list: WhatsAppContactLoad,
  waId: string,
  replace: (contact: WhatsAppContact) => WhatsAppContact,
): WhatsAppContactLoad {
  const index = list.findIndex((contact) => contact.waId === waId);
  if (index < 0) return list;
  const next = list.slice();
  next[index] = replace(list[index]);
  return contactLoad(next, list.truncated);
}

/**
 * The stage counts after a contact moved from one stage to another. Counts are a floor and the
 * relay's own numbers replace these when they are read again, so this only keeps the column
 * totals from lagging behind the cards.
 */
export function moveStageCount(
  counts: WhatsAppStageCounts | null | undefined,
  from: WhatsAppStage,
  to: WhatsAppStage,
): WhatsAppStageCounts | null | undefined {
  if (!counts || from === to) return counts;
  const stageCounts = { ...counts.stageCounts };
  const was = stageCounts[from];
  if (was !== undefined) stageCounts[from] = Math.max(0, was - 1);
  stageCounts[to] = (stageCounts[to] ?? 0) + 1;
  return { ...counts, stageCounts };
}
