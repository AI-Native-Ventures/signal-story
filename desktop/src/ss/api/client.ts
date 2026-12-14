/**
 * The Signal Story REST client: typed calls to `/api/ss/*` on the relay, every request signed with NIP-98 (kind 27235,
 * tags `u`, `method` and, when there is a body, `payload`) by the device key through the native host's signing
 * command. The host holds the key; this file only builds the event to sign and the header from the signed result.
 *
 * Errors are `SsApiError` with the relay's own `{ error, message }` code, never a raw response body.
 */

import type { HomeVm } from "../shared/home.ts";

const NIP98_KIND = 27235;
const DEFAULT_TIMEOUT_MS = 15_000;
const MAX_RESPONSE_BYTES = 256 * 1024;

/** What the native host signs for us (its `sign_event` command, as `signRelayEvent` calls it). */
export type SignEvent = (input: {
  kind: number;
  content: string;
  tags: string[][];
}) => Promise<unknown>;

/** The machine codes the app acts on. Any other code the relay sends is kept as text. */
export type SsApiErrorCode =
  | "link_used_or_expired"
  | "bad_signature"
  | "device_in_use"
  | "device_signed_out"
  | "not_signed_in"
  | "slow_down"
  | "too_soon"
  | "too_many_links"
  | "unavailable"
  | "network_error"
  | "timeout"
  | "insecure_transport"
  | "invalid_base_url"
  | "invalid_response"
  | "signing_failed"
  | (string & {});

export class SsApiError extends Error {
  readonly code: SsApiErrorCode;
  readonly status: number;
  readonly retryAfterSeconds?: number;
  /** The relay's whole error body, for the screens that read more than the code (a 409's moved key, a 422's list). */
  readonly body?: Record<string, unknown>;

  constructor(
    code: SsApiErrorCode,
    options: {
      status?: number;
      message?: string;
      retryAfterSeconds?: number;
      body?: Record<string, unknown>;
    } = {},
  ) {
    super(options.message ?? code);
    this.name = "SsApiError";
    this.code = code;
    this.status = options.status ?? 0;
    this.retryAfterSeconds = options.retryAfterSeconds;
    this.body = options.body;
  }
}

/** One setting as `GET /api/ss/rules/settings` lists it: its value, its version and its kind and range. */
export type RulesSettingRow = {
  key: string;
  value: unknown;
  version: number;
  default: unknown;
  kind: string;
  min?: number;
  max?: number;
  allowed?: string[];
};

/** One change in a batch save: the version is the one the value was read at. */
export type RulesSettingChange = {
  key: string;
  value: unknown;
  expectedVersion: number;
};

/** What a batch save answers: each key with the value now in force and its new version. */
export type RulesSettingsSaved = {
  changes: Array<{ key: string; value: unknown; version: number }>;
};

/** One sending number as `GET /api/ss/sending` lists it (only what Rules and timers reads). */
export type SendingNumberRow = { id: string; newChatsPerDay: number };

/** `GET /api/ss/sending`: the numbers and the send window (only what Rules and timers reads). */
export type SendingView = {
  numbers: SendingNumberRow[];
  windowStart: string;
  windowEnd: string;
};

export type SsAdminRole = "everything" | "run_the_day" | "see_money";

/** `GET /api/ss/me`. */
export type SsMe = {
  id: string;
  email: string;
  name: string;
  cell: string | null;
  photoMediaId: string | null;
  role: SsAdminRole;
  status: "active" | "removed";
  notify: Record<string, unknown>;
  permissions: string[];
};

export type ExchangeInput = {
  token: string;
  devicePubkey: string;
  deviceName: string;
  platform: "macos" | "windows";
  signature: string;
};

export type SsApiOptions = {
  /** The relay's HTTPS origin (or an http loopback address in tests). Read on every request. */
  baseUrl: string | (() => string | Promise<string>);
  sign: SignEvent;
  fetcher?: typeof fetch;
  timeoutMs?: number;
};

function isLoopback(hostname: string): boolean {
  const host = hostname.replace(/^\[|\]$/g, "").toLowerCase();
  return host === "localhost" || host === "127.0.0.1" || host === "::1";
}

/** The origin a request is signed for. Only https, or http to this computer, and nothing but an origin. */
export function normalizeBaseUrl(raw: string): string {
  let url: URL;
  try {
    url = new URL(raw);
  } catch {
    throw new SsApiError("invalid_base_url");
  }
  if (url.username || url.password || url.search || url.hash) {
    throw new SsApiError("invalid_base_url");
  }
  if (
    url.protocol !== "https:" &&
    !(url.protocol === "http:" && isLoopback(url.hostname))
  ) {
    throw new SsApiError("insecure_transport");
  }
  return url.origin;
}

async function sha256Hex(text: string): Promise<string> {
  const digest = await crypto.subtle.digest(
    "SHA-256",
    new TextEncoder().encode(text),
  );
  return Array.from(new Uint8Array(digest), (b) =>
    b.toString(16).padStart(2, "0"),
  ).join("");
}

function base64(text: string): string {
  const bytes = new TextEncoder().encode(text);
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary);
}

function record(value: unknown): Record<string, unknown> | null {
  return typeof value === "object" && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

async function readBody(response: Response): Promise<unknown> {
  const tooBig = () =>
    new SsApiError("invalid_response", { status: response.status });
  const declared = Number(response.headers.get("content-length"));
  if (Number.isFinite(declared) && declared > MAX_RESPONSE_BYTES) {
    await response.body?.cancel().catch(() => undefined);
    throw tooBig();
  }
  // Read in pieces and stop at the cap: the bytes counted are the bytes held, so a body without a length (or one that
  // lies about it) cannot grow past the cap in memory.
  let text = "";
  if (response.body) {
    const reader = response.body.getReader();
    const decoder = new TextDecoder();
    let bytes = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      bytes += value.byteLength;
      if (bytes > MAX_RESPONSE_BYTES) {
        await reader.cancel().catch(() => undefined);
        throw tooBig();
      }
      text += decoder.decode(value, { stream: true });
    }
    text += decoder.decode();
  }
  if (text === "") return null;
  try {
    return JSON.parse(text);
  } catch {
    return undefined;
  }
}

export function createSsApi(options: SsApiOptions) {
  const fetcher = options.fetcher ?? ((...args) => fetch(...args));
  const timeoutMs = options.timeoutMs ?? DEFAULT_TIMEOUT_MS;

  async function origin(): Promise<string> {
    const raw =
      typeof options.baseUrl === "function"
        ? await options.baseUrl()
        : options.baseUrl;
    return normalizeBaseUrl(raw);
  }

  async function authorization(
    url: string,
    method: string,
    body: string | undefined,
  ): Promise<string> {
    const tags = [
      ["u", url],
      ["method", method],
    ];
    if (body !== undefined) tags.push(["payload", await sha256Hex(body)]);
    // The nonce keeps two requests signed in the same second from sharing an event id (the relay refuses a repeat).
    tags.push(["nonce", crypto.randomUUID()]);
    let event: unknown;
    try {
      event = await options.sign({ kind: NIP98_KIND, content: "", tags });
    } catch {
      throw new SsApiError("signing_failed");
    }
    return `Nostr ${base64(JSON.stringify(event))}`;
  }

  async function request<T>(
    method: "GET" | "POST" | "PATCH" | "PUT",
    path: string,
    payload: unknown,
    parse: (body: Record<string, unknown>) => T,
  ): Promise<T> {
    const base = await origin();
    const url = `${base}${path}`;
    const body = payload === undefined ? undefined : JSON.stringify(payload);
    const headers: Record<string, string> = {
      accept: "application/json",
      authorization: await authorization(url, method, body),
    };
    if (body !== undefined) headers["content-type"] = "application/json";

    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), timeoutMs);
    let response: Response;
    try {
      response = await fetcher(url, {
        method,
        headers,
        body,
        signal: controller.signal,
        credentials: "omit",
        cache: "no-store",
        redirect: "error",
      });
    } catch (error) {
      throw new SsApiError(
        controller.signal.aborted ? "timeout" : "network_error",
        { message: error instanceof Error ? error.name : undefined },
      );
    } finally {
      clearTimeout(timer);
    }

    const parsed = await readBody(response);
    if (!response.ok) {
      const failure = record(parsed);
      const retry = Number(failure?.retryAfterSeconds);
      throw new SsApiError(
        typeof failure?.error === "string" ? failure.error : "unavailable",
        {
          status: response.status,
          message:
            typeof failure?.message === "string" ? failure.message : undefined,
          retryAfterSeconds:
            Number.isFinite(retry) && retry > 0 ? retry : undefined,
          body: failure ?? undefined,
        },
      );
    }
    const ok = record(parsed);
    if (!ok)
      throw new SsApiError("invalid_response", { status: response.status });
    return parse(ok);
  }

  return {
    /** Ask for a sign-in link. Always accepted for a well-formed address, known or not (the relay never says which). */
    requestLink(email: string): Promise<{ retryAfterSeconds: number }> {
      return request("POST", "/api/ss/auth/link", { email }, (body) => ({
        retryAfterSeconds:
          typeof body.retryAfterSeconds === "number"
            ? body.retryAfterSeconds
            : 30,
      }));
    },

    /** Spend the token from the link: registers this computer as a device of the admin the link was sent to. */
    exchange(
      input: ExchangeInput,
    ): Promise<{ adminId: string; role: SsAdminRole }> {
      return request("POST", "/api/ss/auth/exchange", input, (body) => {
        if (typeof body.adminId !== "string" || typeof body.role !== "string") {
          throw new SsApiError("invalid_response");
        }
        return { adminId: body.adminId, role: body.role as SsAdminRole };
      });
    },

    /** The admin this computer is signed in as. `not_signed_in` or `device_signed_out` when it is not. */
    me(): Promise<SsMe> {
      return request("GET", "/api/ss/me", undefined, (body) => {
        if (typeof body.id !== "string" || typeof body.role !== "string") {
          throw new SsApiError("invalid_response");
        }
        return body as unknown as SsMe;
      });
    },

    /** `GET /api/ss/connections`: the rows the connection pages read (status, mode, the last check's code and detail). */
    connections(): Promise<{ rows: Array<Record<string, unknown>> }> {
      return request("GET", "/api/ss/connections", undefined, (body) => {
        if (!Array.isArray(body.rows)) throw new SsApiError("invalid_response");
        return body as { rows: Array<Record<string, unknown>> };
      });
    },

    /**
     * Link WhatsApp Business to one of Colony's numbers: `POST /api/ss/connections/whatsapp_business` with
     * `config.connection_id`. There is no key in this call. The relay refuses an id it does not know (422
     * `connection_not_found`) and a missing one (400 `connection_required`); both keep their code on the error.
     */
    linkWhatsapp(connectionId: string): Promise<void> {
      return request(
        "POST",
        "/api/ss/connections/whatsapp_business",
        { config: { connection_id: connectionId } },
        () => undefined,
      );
    },

    /**
     * The Home page's figures, already worded for display by the relay (`GET /api/ss/home`). `forbidden` for a role without
     * the Home view. The shape is the screen's view model, so nothing is combined here.
     */
    home(): Promise<HomeVm> {
      return request("GET", "/api/ss/home", undefined, (body) => {
        if (
          typeof body.firstName !== "string" ||
          typeof body.needsCount !== "number" ||
          record(body.clients) === null ||
          record(body.pipeline) === null ||
          record(body.funnel) === null
        ) {
          throw new SsApiError("invalid_response");
        }
        return body as unknown as HomeVm;
      });
    },

    /** `GET /api/ss/rules/settings`: every setting Rules and timers may change that the relay has registered. */
    rulesSettings(): Promise<{ settings: RulesSettingRow[] }> {
      return request("GET", "/api/ss/rules/settings", undefined, (body) => {
        if (!Array.isArray(body.settings))
          throw new SsApiError("invalid_response");
        return body as unknown as { settings: RulesSettingRow[] };
      });
    },

    /**
     * `POST /api/ss/rules/settings/batch`: every change or none, in one transaction. A refusal keeps the relay's body on
     * the error: a 422 lists `errors` (one per bad key), a 409 names the `key` that moved with its `version` and `value`.
     */
    saveRulesSettings(
      changes: RulesSettingChange[],
    ): Promise<RulesSettingsSaved> {
      return request(
        "POST",
        "/api/ss/rules/settings/batch",
        { changes },
        (body) => {
          if (!Array.isArray(body.changes))
            throw new SsApiError("invalid_response");
          return body as unknown as RulesSettingsSaved;
        },
      );
    },

    /** `GET /api/ss/sending`: the sending numbers and the send window. */
    sending(): Promise<SendingView> {
      return request("GET", "/api/ss/sending", undefined, (body) => {
        if (
          !Array.isArray(body.numbers) ||
          typeof body.windowStart !== "string" ||
          typeof body.windowEnd !== "string"
        )
          throw new SsApiError("invalid_response");
        return body as unknown as SendingView;
      });
    },

    /** `PUT /api/ss/sending`: the send window, checked for order under one lock. */
    saveSendingWindow(window: {
      windowStart?: string;
      windowEnd?: string;
    }): Promise<void> {
      return request("PUT", "/api/ss/sending", window, () => undefined);
    },

    /** `PUT /api/ss/sending/numbers/{id}`: one number's new chats a day. */
    saveSendingNumberCap(id: string, cap: number): Promise<void> {
      return request(
        "PUT",
        `/api/ss/sending/numbers/${encodeURIComponent(id)}`,
        { cap },
        () => undefined,
      );
    },

    /**
     * The computer row for this device, or `null` when this device has none yet (the first-run case). The computers
     * route arrives with its own task; until the relay has it, a 404 means no row.
     */
    async thisComputer(): Promise<{ id: string; name: string } | null> {
      try {
        return await request(
          "GET",
          "/api/ss/computers/this",
          undefined,
          (body) => {
            if (typeof body.id !== "string")
              throw new SsApiError("invalid_response");
            return {
              id: body.id,
              name: typeof body.name === "string" ? body.name : "",
            };
          },
        );
      } catch (error) {
        if (error instanceof SsApiError && error.status === 404) return null;
        throw error;
      }
    },
  };
}

export type SsApi = ReturnType<typeof createSsApi>;
