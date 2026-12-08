import type {
  WhatsAppLeadStatus,
  WhatsAppMediaType,
  WhatsAppMessage,
  WhatsAppMessageState,
  WhatsAppQuality,
} from "./whatsappOutreachModels";

const DAY_MS = 24 * 60 * 60 * 1000;

export function maskWhatsAppNumber(value: string): string {
  const digits = value.replace(/\D/gu, "");
  if (digits.length < 7) return value;
  if (digits.startsWith("27") && digits.length >= 9) {
    return `+27 ${digits.slice(2, 4)} *** ${digits.slice(-4)}`;
  }
  return `+${digits.slice(0, 3)} **** ${digits.slice(-4)}`;
}

export function formatWhatsAppPhoneNumber(value: string): string {
  const digits = value.replace(/\D/gu, "");
  if (digits.startsWith("27") && digits.length === 11) {
    return `+27 ${digits.slice(2, 4)} ${digits.slice(4, 7)} ${digits.slice(7)}`;
  }
  return value.trim();
}

export function isWhatsAppPhoneLikeName(value: string): boolean {
  const name = value.trim();
  return (
    /^[+]?([\d\s().-])+$/u.test(name) && name.replace(/\D/gu, "").length >= 7
  );
}

/** Format a WhatsApp id or E.164 number for display without hiding digits. */
export function formatWhatsAppNumber(value: string): string {
  const digits = value.replace(/\D/gu, "");
  if (digits.length === 11 && digits.startsWith("27")) {
    return `+27 ${digits.slice(2, 4)} ${digits.slice(4, 7)} ${digits.slice(7)}`;
  }
  if (value.trim().startsWith("+") && digits.length > 0) {
    return `+${digits}`;
  }
  return value.trim() || digits;
}

export function isWhatsAppReplyWindowOpen(
  lastInboundAt: string | number | null,
  nowMs: number,
): boolean {
  const inboundMs =
    typeof lastInboundAt === "string"
      ? Date.parse(lastInboundAt)
      : lastInboundAt;
  if (
    typeof inboundMs !== "number" ||
    !Number.isFinite(inboundMs) ||
    !Number.isFinite(nowMs)
  ) {
    return false;
  }
  return nowMs >= inboundMs && nowMs < inboundMs + DAY_MS;
}

export function getWhatsAppDailyCapProgress(
  sentToday: number,
  dailyCap: number,
): { sent: number; cap: number; remaining: number; percentage: number } {
  const sent = Number.isFinite(sentToday)
    ? Math.max(0, Math.floor(sentToday))
    : 0;
  const cap = Number.isFinite(dailyCap)
    ? Math.min(1000, Math.max(0, Math.floor(dailyCap)))
    : 30;
  return {
    sent,
    cap,
    remaining: Math.max(0, cap - sent),
    percentage: cap === 0 ? 0 : Math.min(100, Math.round((sent / cap) * 100)),
  };
}

export function whatsappLeadStatusLabel(status: WhatsAppLeadStatus): string {
  switch (status) {
    case "not-contacted":
      return "Not contacted";
    case "in-batch":
      return "In batch";
    case "sent":
      return "Sent";
    case "replied":
      return "Replied";
    case "opted-out":
      return "Opted out";
  }
}

export function whatsappDeliveryLabel(
  state: WhatsAppMessageState,
  failureReason?: string | null,
  sendsAt?: string | null,
  nowMs = Date.now(),
): string {
  if (state === "failed") {
    const reason = failureReason?.trim();
    return reason ? `Failed: ${reason}` : "Failed";
  }
  switch (state) {
    case "sent":
      return "Sent";
    case "delivered":
      return "Delivered";
    case "read":
      return "Read";
    case "draft":
      return "Draft, needs approval";
    case "rejected":
      return "Rejected";
    case "queued":
      return whatsappQueuedScheduleLabel(sendsAt, nowMs);
    case "sending":
      return "Sending";
    case "unconfirmed":
      return "Unconfirmed, check before retrying";
  }
}

const JOHANNESBURG_DAY_FORMAT = new Intl.DateTimeFormat("en-CA", {
  year: "numeric",
  month: "2-digit",
  day: "2-digit",
  timeZone: "Africa/Johannesburg",
});

export function whatsappQueuedScheduleLabel(
  sendsAt: string | null | undefined,
  nowMs = Date.now(),
): string {
  if (!sendsAt) return "Queued to send";
  const sendMs = Date.parse(sendsAt);
  if (!Number.isFinite(sendMs) || sendMs <= nowMs) return "Queued to send";

  const sendDay = JOHANNESBURG_DAY_FORMAT.format(new Date(sendMs));
  const today = JOHANNESBURG_DAY_FORMAT.format(new Date(nowMs));
  if (sendDay === today) {
    const time = new Intl.DateTimeFormat("en-ZA", {
      hour: "2-digit",
      minute: "2-digit",
      hourCycle: "h23",
      timeZone: "Africa/Johannesburg",
    }).format(new Date(sendMs));
    return `Sends today at ${time}`;
  }

  const tomorrow = JOHANNESBURG_DAY_FORMAT.format(new Date(nowMs + DAY_MS));
  return sendDay === tomorrow ? "Sends tomorrow at 08:00" : "Queued to send";
}

export function whatsappQualityLabel(quality: WhatsAppQuality | null): string {
  if (!quality) return "Unavailable";
  switch (quality) {
    case "green":
      return "Green";
    case "yellow":
      return "Yellow";
    case "red":
      return "Red";
  }
}

export function contactWhatsAppStatus(input: {
  optedOut: boolean;
  replied: boolean;
  sent: boolean;
  inBatch: boolean;
}): WhatsAppLeadStatus {
  if (input.optedOut) return "opted-out";
  if (input.replied) return "replied";
  if (input.inBatch) return "in-batch";
  if (input.sent) return "sent";
  return "not-contacted";
}

/**
 * One line for a list or a quote: what the customer wrote, or a plain sentence about the
 * picture, sticker or voice note they sent. Never the bracket placeholder.
 */
/** A message's words: the relay's stand-in for an undescribed type becomes a plain sentence. */
export function whatsappMessageText(message: WhatsAppMessage): string {
  return message.kind === "other" && message.text === "[unsupported message]"
    ? "Sent a message type that cannot be shown here"
    : message.text;
}

export function whatsappMessagePreview(message: WhatsAppMessage): string {
  const media = message.media;
  if (!media) return whatsappMessageText(message);
  const caption = media.caption?.trim();
  const sentence: Record<WhatsAppMediaType, string> = {
    image: "Sent a photo",
    video: "Sent a video",
    audio: "Sent an audio file",
    voice: "Sent a voice note",
    document: media.filename ? `Sent ${media.filename}` : "Sent a document",
    sticker: "Sent a sticker",
    location: media.name
      ? `Shared a location: ${media.name}`
      : "Shared a location",
    contacts: "Shared a contact card",
  };
  return caption ? `${sentence[media.type]}: ${caption}` : sentence[media.type];
}

/** The list line for a chat: its latest message in words, or `null` for an empty chat. */
export function whatsappLatestPreview(
  message: WhatsAppMessage | undefined,
): string | null {
  return message ? whatsappMessagePreview(message) : null;
}
