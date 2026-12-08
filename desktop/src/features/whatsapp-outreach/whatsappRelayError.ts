/**
 * A WhatsApp relay refusal that keeps the HTTP status and the relay's error code, so a screen
 * can tell "this relay has no such endpoint" (404) from "Meta refused this account".
 */
export class WhatsAppRelayError extends Error {
  readonly status: number;
  readonly code: string | null;

  constructor(message: string, status: number, code: string | null = null) {
    super(message);
    this.name = "WhatsAppRelayError";
    this.status = status;
    this.code = code;
  }
}

/** The status and code of any error a relay request or the e2e mock threw. */
export function relayErrorDetails(error: unknown): {
  status: number | null;
  code: string | null;
} {
  const value = (typeof error === "object" ? error : null) as {
    status?: unknown;
    code?: unknown;
  } | null;
  return {
    status: typeof value?.status === "number" ? value.status : null,
    code: typeof value?.code === "string" ? value.code : null,
  };
}

/** True when the relay answered 404: it is older than the endpoint that was called. */
export function isWhatsAppEndpointMissing(error: unknown): boolean {
  return relayErrorDetails(error).status === 404;
}
