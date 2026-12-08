/**
 * The design brief of a lead: what the designer agent needs to make a website preview once the
 * lead is "Approved for Design", and where that design and its hosted site stand. The relay
 * stores it and checks every field; this module reads its answer, builds the change a person
 * makes, and says what a card, the contact record and Needs you should show for it.
 */
import { safeCallLink } from "./whatsappCallBrief";

/** What the designer agent needs, and where its work stands. Additive: an older relay omits it. */
export type WhatsAppDesignBrief = Readonly<{
  /** What the owner found on Google. */
  note: string | null;
  /** Facebook, Instagram, TikTok, another site. Only `http` and `https` addresses are kept. */
  links: readonly string[];
  /** Hex pubkey of the agent that designs. Never a person. */
  designer: string | null;
  requestedAt: number | null;
  /** Set while the designer has claimed the design. */
  startedAt: number | null;
  attempts: number;
  failedReason: string | null;
  canvasUrl: string | null;
  readyAt: number | null;
  approvedAt: number | null;
  approvedBy: string | null;
  /** Set while the designer has claimed the hosting. */
  hostStartedAt: number | null;
  hostAttempts: number;
  hostFailedReason: string | null;
  siteUrl: string | null;
  hostedAt: number | null;
}>;

/** An agent that can design, from the Outreach channel. */
export type WhatsAppDesigner = Readonly<{
  pubkey: string;
  name: string | null;
}>;

/** The fields of the form a person fills when a lead is approved for design. */
export type DesignBriefDraft = Readonly<{
  designer: string;
  note: string;
  links: readonly string[];
}>;

/** The `designBrief` part of a contact update. All three fields are always sent together. */
export type DesignBriefChange = {
  note: string | null;
  links: string[];
  designer: string;
};

/** Longest note the relay stores, in characters. */
export const DESIGN_NOTE_MAX_CHARS = 4000;
/** Longest link the relay stores, in characters. */
export const DESIGN_LINK_MAX_CHARS = 500;
/** Most links a brief holds. */
export const DESIGN_MAX_LINKS = 8;

const PUBKEY = /^[0-9a-f]{64}$/iu;

function text(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

function pubkey(value: unknown): string | null {
  return typeof value === "string" && PUBKEY.test(value)
    ? value.toLowerCase()
    : null;
}

function seconds(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) && value > 0
    ? Math.floor(value)
    : null;
}

function count(value: unknown): number {
  return typeof value === "number" && Number.isFinite(value) && value > 0
    ? Math.floor(value)
    : 0;
}

/**
 * Reads a contact's `designBrief`. A missing or unreadable brief is `null`, never an error:
 * the field is additive and must not take the contact list down with it. A web address that
 * is not `http` or `https` is dropped, so nothing unsafe is ever opened from a card.
 */
export function parseWhatsAppDesignBrief(
  value: unknown,
): WhatsAppDesignBrief | null {
  if (value === null || typeof value !== "object" || Array.isArray(value)) {
    return null;
  }
  const brief = value as Record<string, unknown>;
  const links: string[] = [];
  if (Array.isArray(brief.links)) {
    for (const raw of brief.links) {
      const link = safeCallLink(raw);
      if (link && !links.includes(link)) links.push(link);
    }
  }
  return {
    note: text(brief.note),
    links,
    designer: pubkey(brief.designer),
    requestedAt: seconds(brief.requestedAt),
    startedAt: seconds(brief.startedAt),
    attempts: count(brief.attempts),
    failedReason: text(brief.failedReason),
    canvasUrl: safeCallLink(brief.canvasUrl),
    readyAt: seconds(brief.readyAt),
    approvedAt: seconds(brief.approvedAt),
    approvedBy: pubkey(brief.approvedBy),
    hostStartedAt: seconds(brief.hostStartedAt),
    hostAttempts: count(brief.hostAttempts),
    hostFailedReason: text(brief.hostFailedReason),
    siteUrl: safeCallLink(brief.siteUrl),
    hostedAt: seconds(brief.hostedAt),
  };
}

/** Reads the `designers` answer. Rows that are not an agent with a pubkey are left out. */
export function parseWhatsAppDesigners(value: unknown): WhatsAppDesigner[] {
  if (value === null || typeof value !== "object") {
    throw new Error("The relay returned an unreadable list of designers.");
  }
  const rows = (value as { designers?: unknown }).designers;
  if (!Array.isArray(rows)) {
    throw new Error("The relay returned an unreadable list of designers.");
  }
  const designers: WhatsAppDesigner[] = [];
  for (const row of rows) {
    if (row === null || typeof row !== "object") continue;
    const candidate = row as Record<string, unknown>;
    const key = pubkey(candidate.pubkey);
    if (!key || designers.some((designer) => designer.pubkey === key)) continue;
    designers.push({ pubkey: key, name: text(candidate.name) });
  }
  return designers;
}

/** How a designer is named in a list: their name, else plain words. A key is never shown. */
export function designerLabel(designer: WhatsAppDesigner): string {
  return designer.name ?? "An agent with no name yet";
}

/** The form as it opens: the stored brief (to redo or retry), else the person's last pick. */
export function designBriefDraftFor(
  brief: WhatsAppDesignBrief | null | undefined,
  lastDesigner: string | null | undefined,
): DesignBriefDraft {
  return {
    designer: brief?.designer ?? pubkey(lastDesigner) ?? "",
    note: brief?.note ?? "",
    links: brief?.links ?? [],
  };
}

/**
 * One link as the relay stores it: trimmed, with `https://` added when no scheme was typed. The
 * relay refuses anything that is not `http` or `https`, so a pasted `facebook.com/acme` must
 * be completed here. An empty field is `null`. A value that is still not a web address is an
 * error with plain words.
 */
export function normalizeDesignLink(
  raw: string,
): { ok: true; link: string | null } | { ok: false; reason: string } {
  const typed = raw.trim();
  if (typed.length === 0) return { ok: true, link: null };
  const withScheme = /^[a-z][a-z0-9+.-]*:\/\//iu.test(typed)
    ? typed
    : /^[a-z][a-z0-9+.-]*:/iu.test(typed)
      ? typed
      : `https://${typed}`;
  const link = safeCallLink(withScheme);
  const host = link ? new URL(link).hostname : "";
  if (!link || (!host.includes(".") && host !== "localhost")) {
    return {
      ok: false,
      reason: `"${typed.slice(0, 40)}" is not a full web address.`,
    };
  }
  if (link.length > DESIGN_LINK_MAX_CHARS) {
    return {
      ok: false,
      reason: `The link is longer than ${DESIGN_LINK_MAX_CHARS} characters.`,
    };
  }
  return { ok: true, link };
}

/**
 * The brief a person filled in, as the relay wants it. Every link goes through
 * `normalizeDesignLink`; empty rows are dropped. Refuses a missing designer, a link that is
 * not a web address (with the row it is in, so the form can say so on that row), more than
 * eight links, and a note that is too long.
 */
export function designBriefChange(draft: DesignBriefDraft):
  | { ok: true; change: DesignBriefChange }
  | {
      ok: false;
      reason: string;
      field: "designer" | "note" | "links";
      /** For a link that is refused: its position in the form. */
      row?: number;
    } {
  const designer = pubkey(draft.designer);
  if (!designer) {
    return { ok: false, field: "designer", reason: "Pick who designs it." };
  }
  const note = draft.note.trim();
  if (note.length > DESIGN_NOTE_MAX_CHARS) {
    return {
      ok: false,
      field: "note",
      reason: `The note is longer than ${DESIGN_NOTE_MAX_CHARS} characters.`,
    };
  }
  const links: string[] = [];
  for (const [row, raw] of draft.links.entries()) {
    const result = normalizeDesignLink(raw);
    if (!result.ok) {
      return { ok: false, field: "links", reason: result.reason, row };
    }
    if (result.link && !links.includes(result.link)) links.push(result.link);
  }
  if (links.length > DESIGN_MAX_LINKS) {
    return {
      ok: false,
      field: "links",
      reason: `Add at most ${DESIGN_MAX_LINKS} links.`,
    };
  }
  return { ok: true, change: { note: note || null, links, designer } };
}

/** The brief as the relay holds it, ready to send again unchanged (Try again). */
export function storedDesignBriefChange(
  brief: WhatsAppDesignBrief | null | undefined,
): DesignBriefChange | null {
  if (!brief?.designer) return null;
  return {
    note: brief.note,
    links: [...brief.links],
    designer: brief.designer,
  };
}

/** What a person can do on a card of the design flow. */
export type DesignAction =
  | "open_design"
  | "approve"
  | "redo"
  | "try_again"
  | "approve_again"
  | "open_site";

export type DesignPhase =
  | "waiting"
  | "designing"
  | "design_failed"
  | "ready"
  | "hosting"
  | "host_failed"
  | "online";

export type DesignCardState = Readonly<{
  phase: DesignPhase;
  /** One short line for the card, or `null` when the card has nothing to say. */
  line: string | null;
  actions: readonly DesignAction[];
}>;

function agentName(name: string | null | undefined): string {
  return name?.trim() || "the designer";
}

/**
 * What a card of the design flow says and offers. `null` for a contact outside the flow.
 * Approving is for owners and admins only (`canApprove`); changing the brief is for anyone who
 * can edit the lead (`canEdit`). A failure is shown with its reason and the one way out.
 */
export function designCardState(
  contact: Readonly<{
    stage: string;
    designBrief?: WhatsAppDesignBrief | null;
  }>,
  input: {
    designerName?: string | null;
    canApprove: boolean;
    canEdit: boolean;
  },
): DesignCardState | null {
  const brief = contact.designBrief ?? null;
  const designer = agentName(input.designerName);
  if (contact.stage === "approved_for_design") {
    if (brief?.failedReason) {
      return {
        phase: "design_failed",
        line: `Failed: ${brief.failedReason}`,
        actions: input.canEdit ? ["try_again"] : [],
      };
    }
    if (brief?.startedAt) {
      return {
        phase: "designing",
        line: `${designer} is designing`,
        actions: [],
      };
    }
    return { phase: "waiting", line: `Waiting for ${designer}`, actions: [] };
  }
  if (contact.stage === "design_ready") {
    const open: DesignAction[] = brief?.canvasUrl ? ["open_design"] : [];
    if (brief?.approvedAt) {
      if (brief.hostFailedReason) {
        return {
          phase: "host_failed",
          line: `Failed: ${brief.hostFailedReason}`,
          actions: [
            ...open,
            ...(input.canApprove ? ["approve_again" as const] : []),
          ],
        };
      }
      return { phase: "hosting", line: "Putting it online", actions: open };
    }
    return {
      phase: "ready",
      line: null,
      actions: [
        ...open,
        ...(input.canApprove ? ["approve" as const] : []),
        ...(input.canEdit ? ["redo" as const] : []),
      ],
    };
  }
  if (contact.stage === "ready_to_show" || contact.stage === "shown") {
    return {
      phase: "online",
      line: null,
      actions: brief?.siteUrl ? ["open_site"] : [],
    };
  }
  return null;
}

/** What Needs you asks for: a design to approve, or one that failed and needs a decision. */
export type DesignNeed = "approve" | "design_failed" | "host_failed";

/**
 * The reason a lead is on Needs you for its design, or `null` when it is not. A design that
 * waits for approval comes first, then a design or hosting job that failed.
 */
export function designNeed(
  contact: Readonly<{
    stage: string;
    designBrief?: WhatsAppDesignBrief | null;
  }>,
): DesignNeed | null {
  const brief = contact.designBrief ?? null;
  if (contact.stage === "design_ready") {
    if (brief?.approvedAt) return brief.hostFailedReason ? "host_failed" : null;
    return "approve";
  }
  if (contact.stage === "approved_for_design" && brief?.failedReason) {
    return "design_failed";
  }
  return null;
}
