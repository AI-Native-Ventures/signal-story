/**
 * Several WhatsApp numbers per company. The relay reports them as `status.numbers`; a relay
 * from before this feature omits that list and the one number is read from the status
 * singletons instead. Everything here is pure so the specs can pin it without a screen.
 */
import type { WhatsAppQuality } from "./whatsappOutreachModels";

/** Why one number is not sending. `null` on a number that is. */
export type WhatsAppNumberPauseReason =
  | "owner"
  | "quality"
  | "meta"
  | "token"
  | "payment";

export type WhatsAppNumber = Readonly<{
  connectionId: string;
  displayPhoneNumber: string | null;
  verifiedName: string | null;
  wabaId: string | null;
  quality: WhatsAppQuality | null;
  phoneStatus: string | null;
  sending: boolean;
  pauseReason: WhatsAppNumberPauseReason | null;
  pauseDetail: string | null;
  newChatsSentToday: number;
  /** Approved templates in this number's account. `null` from a relay that does not say. */
  templatesApproved: number | null;
  /** This number's own daily cap on new chats. `null` from a relay with one company cap. */
  dailyNewChatCap: number | null;
  /** What is left of that cap today. `null` when the relay does not say. */
  newChatsLeftToday: number | null;
}>;

/** The status singletons a one-number company is read from. */
export type WhatsAppStatusSingletons = Readonly<{
  connected: boolean;
  connectionId: string | null;
  displayPhoneNumber: string | null;
  verifiedName: string | null;
  quality: WhatsAppQuality | null;
  phoneStatus: string | null;
  newChatsSentToday: number;
  sendingPaused: boolean;
  ownerPaused: boolean;
  pauseReason: string | null;
}>;

function fail(label: string): never {
  throw new Error(`The relay returned an invalid WhatsApp ${label}.`);
}

function text(value: unknown, label: string): string {
  if (typeof value !== "string") return fail(label);
  return value;
}

function nullableText(value: unknown, label: string): string | null {
  if (value === null || value === undefined) return null;
  return text(value, label);
}

/**
 * Meta's rating as the app shows it. Anything else (Meta's `UNKNOWN`, a value a newer relay
 * adds) is "not rated yet", never an error: one odd rating must not hide the whole status.
 */
export function parseWhatsAppQuality(value: unknown): WhatsAppQuality | null {
  if (typeof value !== "string") return null;
  switch (value.toLowerCase()) {
    case "green":
      return "green";
    case "yellow":
      return "yellow";
    case "red":
      return "red";
    default:
      return null;
  }
}

function parsePauseReason(value: unknown): WhatsAppNumberPauseReason | null {
  return value === "owner" ||
    value === "quality" ||
    value === "meta" ||
    value === "token" ||
    value === "payment"
    ? value
    : null;
}

function parseNumber(value: unknown): WhatsAppNumber {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    return fail("number");
  }
  const entry = value as Record<string, unknown>;
  const sent = entry.newChatsSentToday;
  if (typeof sent !== "number" || !Number.isFinite(sent)) {
    return fail("number's new-chat count");
  }
  if (typeof entry.sending !== "boolean") return fail("number's sending flag");
  return {
    connectionId: text(entry.connectionId, "number id"),
    displayPhoneNumber: nullableText(
      entry.displayPhoneNumber,
      "number's phone number",
    ),
    verifiedName: nullableText(entry.verifiedName, "number's verified name"),
    wabaId: nullableText(entry.wabaId, "number's account id"),
    quality: parseWhatsAppQuality(entry.quality),
    phoneStatus: nullableText(entry.phoneStatus, "number's phone status"),
    sending: entry.sending,
    pauseReason: parsePauseReason(entry.pauseReason),
    pauseDetail: nullableText(entry.pauseDetail, "number's pause detail"),
    newChatsSentToday: Math.max(0, Math.floor(sent)),
    templatesApproved: optionalCount(entry.templatesApproved),
    dailyNewChatCap: optionalCount(entry.dailyNewChatCap),
    newChatsLeftToday: optionalCount(entry.newChatsLeftToday),
  };
}

function optionalCount(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value)
    ? Math.max(0, Math.floor(value))
    : null;
}

/** The one number a relay without `numbers` has, read from the status singletons. */
export function synthesiseWhatsAppNumber(
  status: WhatsAppStatusSingletons,
): readonly WhatsAppNumber[] {
  if (!status.connected) return [];
  const pauseReason: WhatsAppNumberPauseReason | null = !status.sendingPaused
    ? null
    : status.ownerPaused
      ? "owner"
      : status.quality === "red"
        ? "quality"
        : "meta";
  return [
    {
      connectionId: status.connectionId ?? "primary",
      displayPhoneNumber: status.displayPhoneNumber,
      verifiedName: status.verifiedName,
      wabaId: null,
      quality: status.quality,
      phoneStatus: status.phoneStatus,
      sending: !status.sendingPaused,
      pauseReason,
      pauseDetail: status.pauseReason,
      newChatsSentToday: status.newChatsSentToday,
      templatesApproved: null,
      dailyNewChatCap: null,
      newChatsLeftToday: null,
    },
  ];
}

/**
 * Reads `status.numbers`. `reported` is false when the relay sent none (an older relay); the
 * list is then synthesised from `singletons` and the per-number controls stay hidden.
 */
export function parseWhatsAppNumbers(
  raw: unknown,
  singletons: WhatsAppStatusSingletons,
): { numbers: readonly WhatsAppNumber[]; reported: boolean } {
  if (!Array.isArray(raw)) {
    return { numbers: synthesiseWhatsAppNumber(singletons), reported: false };
  }
  const numbers = raw.map(parseNumber);
  if (numbers.length === 0 && singletons.connected) {
    return { numbers: synthesiseWhatsAppNumber(singletons), reported: false };
  }
  return { numbers, reported: true };
}

/** What a number is doing right now, with the company-wide "Pause all" folded in. */
export type WhatsAppNumberState = Readonly<{
  sending: boolean;
  reason: WhatsAppNumberPauseReason | null;
}>;

export function whatsappNumberState(
  number: WhatsAppNumber,
  companyOwnerPaused: boolean,
): WhatsAppNumberState {
  if (companyOwnerPaused && (number.sending || number.pauseReason === null)) {
    return { sending: false, reason: "owner" };
  }
  return { sending: number.sending, reason: number.pauseReason };
}

export type WhatsAppNumberChip = Readonly<{
  label: string;
  tone: "green" | "yellow" | "red" | "muted";
}>;

/**
 * The chip on a number's row: Sending, Paused by Meta, Paused by you, Quality low, Add a card in
 * Meta or Key expired. A number that sends but has no approved template in its account says so,
 * since its first messages cannot go out yet.
 */
export function whatsappNumberChip(
  state: WhatsAppNumberState,
  templatesApproved: number | null = null,
): WhatsAppNumberChip {
  if (state.sending) {
    return templatesApproved === 0
      ? { label: "No templates yet", tone: "yellow" }
      : { label: "Sending", tone: "green" };
  }
  switch (state.reason) {
    case "owner":
      return { label: "Paused by you", tone: "yellow" };
    case "quality":
      return { label: "Quality low", tone: "red" };
    case "token":
      return { label: "Key expired", tone: "red" };
    case "payment":
      return { label: "Add a card in Meta", tone: "red" };
    case "meta":
      return { label: "Paused by Meta", tone: "red" };
    default:
      return { label: "Paused", tone: "muted" };
  }
}

/** The numbers shown as "N today", `numbers.length` on a relay that reports several. */
export type WhatsAppNumbersSummary = Readonly<{
  total: number;
  sendingCount: number;
  paused: readonly WhatsAppNumber[];
  /** Some paused and some sending: the only case the header pill speaks up for. */
  partlyPaused: boolean;
}>;

export function summariseWhatsAppNumbers(
  numbers: readonly WhatsAppNumber[],
  companyOwnerPaused: boolean,
): WhatsAppNumbersSummary {
  const paused = numbers.filter(
    (number) => !whatsappNumberState(number, companyOwnerPaused).sending,
  );
  const sendingCount = numbers.length - paused.length;
  return {
    total: numbers.length,
    sendingCount,
    paused,
    partlyPaused: paused.length > 0 && sendingCount > 0,
  };
}

/**
 * True when the relay gives every number its own daily cap (Addendum 3). An older relay has one
 * company cap and the company cap controls stay.
 */
export function whatsappHasPerNumberCaps(
  numbers: readonly WhatsAppNumber[],
  reported: boolean,
): boolean {
  return (
    reported &&
    numbers.length > 0 &&
    numbers.every((number) => number.dailyNewChatCap !== null)
  );
}

/** "12 of 30 today" with a per-number cap, "12 today" without one. */
export function whatsappNumberTodayLabel(
  number: Pick<WhatsAppNumber, "newChatsSentToday" | "dailyNewChatCap">,
): string {
  return number.dailyNewChatCap === null
    ? `${number.newChatsSentToday} today`
    : `${number.newChatsSentToday} of ${number.dailyNewChatCap} today`;
}

/** The caps of every number added up, for the company's "New chats today" line. */
export function whatsappCapTotal(numbers: readonly WhatsAppNumber[]): number {
  return numbers.reduce(
    (sum, number) => sum + (number.dailyNewChatCap ?? 0),
    0,
  );
}

/**
 * Whether a company-level stop notice (quality, payment, Meta, expired key) may show. With the
 * relay's number list it shows only when NO number can send: one number's stop belongs on that
 * number's row, never in a banner over numbers that still send. An older relay has no list, so
 * its one notice stays.
 */
export function whatsappCompanyNoticesApply(status: {
  numbers: readonly WhatsAppNumber[];
  numbersReported: boolean;
}): boolean {
  return (
    !status.numbersReported || !status.numbers.some((number) => number.sending)
  );
}

/** One template's status on each number, from the merged list of a relay with numbers. */
export type WhatsAppTemplateNumberStatus = Readonly<{
  connectionId: string;
  status: string;
}>;

/**
 * Whether a template may be offered for a send. Where the relay says per number, only a number
 * with the template APPROVED counts: the contact's own number when it is known, otherwise any
 * number that can send. Without that detail (an older relay) the template's own status stands.
 */
export function whatsappTemplateSendable(
  template: {
    status: string;
    numbers?: readonly WhatsAppTemplateNumberStatus[] | null;
  },
  numbers: readonly WhatsAppNumber[],
  contactNumberId: string | null = null,
): boolean {
  const approved = (status: string) =>
    status.toLocaleUpperCase() === "APPROVED";
  if (!template.numbers) return approved(template.status);
  const approvedOn = new Set(
    template.numbers
      .filter((entry) => approved(entry.status))
      .map((entry) => entry.connectionId),
  );
  if (
    contactNumberId !== null &&
    numbers.some((number) => number.connectionId === contactNumberId)
  ) {
    return approvedOn.has(contactNumberId);
  }
  return numbers.some(
    (number) => number.sending && approvedOn.has(number.connectionId),
  );
}

/** The pill text, "1 number paused" or "2 numbers paused". */
export function whatsappPausedPillLabel(pausedCount: number): string {
  return `${pausedCount} ${pausedCount === 1 ? "number" : "numbers"} paused`;
}

/** The composer placeholder, only when the company has more than one number. */
export function whatsappFromNumberPlaceholder(
  name: string,
  fromNumber: string | null,
  numberCount: number,
): string | null {
  if (numberCount < 2 || !fromNumber) return null;
  return `Message ${name} from ${fromNumber}`;
}

/** "Sends from {number}" on a batch, or "Sends from N numbers" when there are several. */
export function whatsappSendsFromLabel(
  numbers: readonly WhatsAppNumber[],
  fallbackNumber: string | null,
): string | null {
  if (numbers.length >= 2) return `Sends from ${numbers.length} numbers`;
  const only = numbers[0]?.displayPhoneNumber ?? fallbackNumber;
  return only ? `Sends from ${only}` : null;
}

/** A WhatsApp account's numbers, as `numbers/available` lists them. */
export type WhatsAppAvailableNumber = Readonly<{
  phoneNumberId: string;
  displayPhoneNumber: string;
  verifiedName: string | null;
  quality: WhatsAppQuality | null;
  status: string | null;
  ready: boolean;
  /** Set when the number is already in Colony. */
  connectionId: string | null;
}>;

export type WhatsAppAvailableAccount = Readonly<{
  wabaId: string;
  numbers: readonly WhatsAppAvailableNumber[];
}>;

function parseAvailableNumber(value: unknown): WhatsAppAvailableNumber {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    return fail("available number");
  }
  const entry = value as Record<string, unknown>;
  if (typeof entry.ready !== "boolean") return fail("number's ready flag");
  return {
    phoneNumberId: text(entry.phoneNumberId, "phone number id"),
    displayPhoneNumber: text(entry.displayPhoneNumber, "phone number"),
    verifiedName: nullableText(entry.verifiedName, "verified name"),
    quality: parseWhatsAppQuality(entry.quality),
    status: nullableText(entry.status, "number status"),
    ready: entry.ready,
    connectionId: nullableText(entry.connectionId, "connection id"),
  };
}

export function parseWhatsAppAvailableAccounts(
  raw: unknown,
): readonly WhatsAppAvailableAccount[] {
  const accounts =
    typeof raw === "object" && raw !== null
      ? (raw as { accounts?: unknown }).accounts
      : undefined;
  if (!Array.isArray(accounts)) return fail("account list");
  return accounts.map((account): WhatsAppAvailableAccount => {
    if (typeof account !== "object" || account === null) {
      return fail("account");
    }
    const entry = account as Record<string, unknown>;
    if (!Array.isArray(entry.numbers)) return fail("account's numbers");
    return {
      wabaId: text(entry.wabaId, "account id"),
      numbers: entry.numbers.map(parseAvailableNumber),
    };
  });
}

/** One number's outcome from `numbers/add`. */
export type WhatsAppAddResult = Readonly<{
  phoneNumberId: string;
  ok: boolean;
  connectionId: string | null;
  code: string | null;
  message: string | null;
  /** Templates copied from the first number's account. `null` when the relay does not say. */
  templatesCopied: number | null;
  templatesFailed: number | null;
}>;

export function parseWhatsAppAddResults(
  raw: unknown,
): readonly WhatsAppAddResult[] {
  const results =
    typeof raw === "object" && raw !== null
      ? (raw as { results?: unknown }).results
      : undefined;
  if (!Array.isArray(results)) return fail("add result");
  return results.map((result): WhatsAppAddResult => {
    if (typeof result !== "object" || result === null) return fail("result");
    const entry = result as Record<string, unknown>;
    if (typeof entry.ok !== "boolean") return fail("result flag");
    return {
      phoneNumberId: text(entry.phoneNumberId, "phone number id"),
      ok: entry.ok,
      connectionId: nullableText(entry.connectionId, "connection id"),
      code: nullableText(entry.code, "error code"),
      message: nullableText(entry.message, "error message"),
      templatesCopied: optionalCount(entry.templatesCopied),
      templatesFailed: optionalCount(entry.templatesFailed),
    };
  });
}

/** The one line shown under a connected number: how its templates fared. */
export function whatsappTemplatesResultLine(
  result: Pick<WhatsAppAddResult, "templatesCopied" | "templatesFailed">,
): string {
  const copied = result.templatesCopied ?? 0;
  const failed = result.templatesFailed ?? 0;
  const plural = (count: number) =>
    `${count} ${count === 1 ? "template" : "templates"}`;
  if (copied > 0 && failed > 0) {
    return `${plural(copied)} copied, ${failed} could not be copied`;
  }
  if (copied > 0) return `${plural(copied)} copied`;
  if (failed > 0) {
    return `${failed} ${failed === 1 ? "template" : "templates"} could not be copied`;
  }
  return "Connected";
}

/** Account ids typed or pasted in one box: split on spaces, commas, semicolons and new lines. */
export function parseWhatsAppAccountIds(input: string): {
  ids: readonly string[];
  invalid: readonly string[];
} {
  const parts = input.split(/[\s,;]+/u).filter(Boolean);
  const ids: string[] = [];
  const invalid: string[] = [];
  for (const part of parts) {
    if (!/^\d+$/u.test(part)) invalid.push(part);
    else if (!ids.includes(part)) ids.push(part);
  }
  return { ids, invalid };
}

/** The relay's code for "Colony's Meta key cannot see that WhatsApp account". */
export const WABA_NOT_VISIBLE_CODE = "whatsapp_waba_not_visible";

/**
 * Plain words for a failed account lookup. The relay's own message is kept for any other
 * failure; the not-visible case says what to do in Meta.
 */
export function whatsappAccountLookupMessage(
  code: string | null,
  message: string,
): string {
  if (code === WABA_NOT_VISIBLE_CODE) {
    return "Signal Story's Meta key cannot see that WhatsApp account. In Meta Business Settings, give the Signal Story system user access to it, then try again.";
  }
  return message;
}
