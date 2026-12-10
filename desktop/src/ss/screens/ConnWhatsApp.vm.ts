import {
  type ConnDetailStatus,
  type ConnectionRowLike,
  connDetailStatus,
} from "./ConnDetail.vm.ts";

/** Meta's quality rating of a number, as the page words it. */
export type WhatsAppQuality = "high" | "medium" | "low" | "unknown";

/** One line of the Setup checklist: done, or still to do. */
export type WhatsAppSetupItem = {
  id: string;
  label: string;
  detail?: string;
  done: boolean;
};

/** One number in the table. */
export type WhatsAppNumberRow = {
  /** Colony's connection id (the one in the webhook address). */
  id: string;
  /** What the page calls it: "Number 1". */
  name: string;
  /** The name people see on WhatsApp. */
  brand: string;
  quality: WhatsAppQuality;
  /** The most new chats we start from it a day. */
  cap: number;
  sentToday: number;
};

/** One line of "Who can send". */
export type WhatsAppSender = { id: string; label: string; value: string };

/**
 * Settings, Connections, WhatsApp Business. The numbers, their quality and caps are Colony's; the badge is Signal Story's
 * own check (Graph status, quality, and a webhook event in the last 24 hours).
 */
export type ConnWhatsAppVm = {
  needsCount?: number;
  status: ConnDetailStatus;
  /** Why the account needs a person: the last check's failure code. */
  errorCode?: string;
  numbersCount: number;
  /** New chats Meta allows a day. The board draws "[META LIMIT]" until Meta's figure is known. */
  newChatsPerDay: string;
  quality: WhatsAppQuality;
  /** "2 min ago", or left out when no message has come in yet. */
  lastMessageIn?: string;
  setup: WhatsAppSetupItem[];
  numbers: WhatsAppNumberRow[];
  whoCanSend: WhatsAppSender[];
};

/** The pieces of the check's `detail` the page reads: each number's quality as the check saw it. */
export type CheckedNumber = { id?: unknown; quality?: unknown };

/** The worst of the qualities the check saw: low, then medium, then high; `unknown` when none were seen. */
export function worstQuality(
  qualities: readonly WhatsAppQuality[],
): WhatsAppQuality {
  if (qualities.includes("low")) return "low";
  if (qualities.includes("medium")) return "medium";
  if (qualities.includes("high")) return "high";
  return "unknown";
}

/** Meta's word (`GREEN`, `YELLOW`, `RED`, `UNKNOWN`) as the page's. */
export function qualityFromMeta(word: unknown): WhatsAppQuality {
  switch (typeof word === "string" ? word.toLowerCase() : "") {
    case "green":
    case "high":
      return "high";
    case "yellow":
    case "medium":
      return "medium";
    case "red":
    case "low":
      return "low";
    default:
      return "unknown";
  }
}

/**
 * The page's top part from the relay's connection row alone (status, why it needs a person, the count and quality of the
 * numbers the last check saw). The numbers table, the setup list and the caps come from Colony's own endpoints and are
 * merged in by the page.
 */
export function connWhatsAppVmFromRow(
  row: ConnectionRowLike,
  rest: Pick<
    ConnWhatsAppVm,
    "newChatsPerDay" | "setup" | "numbers" | "whoCanSend" | "lastMessageIn"
  >,
  needsCount?: number,
): ConnWhatsAppVm {
  const seen = Array.isArray(row.detail?.numbers)
    ? (row.detail?.numbers as CheckedNumber[])
    : [];
  const qualities = seen.map((n) => qualityFromMeta(n.quality));
  return {
    ...(needsCount ? { needsCount } : {}),
    status: connDetailStatus(row.status),
    ...(row.lastErrorCode ? { errorCode: row.lastErrorCode } : {}),
    numbersCount: rest.numbers.length,
    quality: worstQuality(qualities),
    ...rest,
  };
}
