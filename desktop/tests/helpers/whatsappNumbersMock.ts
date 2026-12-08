import type { Page } from "@playwright/test";

/**
 * Several WhatsApp numbers in the mock bridge. It wraps the relay mock that
 * `installWhatsAppMockBridge` already installed, so every older fixture keeps its single
 * number unless a spec opts in here.
 *
 * - `start: "five"` seeds the owner's five numbers: +27 61 534 0627 "Horizon Labs" (RED, paused
 *   by Meta) and four "Signal Story" numbers that are sending.
 * - `start: "one"` seeds only Horizon Labs. `othersIn` says where Meta shows the other four:
 *   `own-accounts` (the default, the owner's real layout) puts each in its OWN WhatsApp account,
 *   so the listing without an id shows only the connected number and the four ids must be
 *   looked up; `same-account` lists them all in the connected account; `other-account` puts them
 *   in one account that needs a lookup by id and an access key (`NUMBERS_GOOD_ACCESS_KEY`).
 * - `freshAccounts` makes the four new numbers wait for a payment method in Meta, as they do on
 *   the real accounts. `numberOverrides` changes single numbers by connection id.
 * - `endpointsMissing` makes `/api/whatsapp/numbers/*` answer 404 while the status still lists
 *   numbers. `oldRelay` is a relay from before this feature: no `numbers` in the status and
 *   404 on the new endpoints.
 */
export type WhatsAppNumbersMockOptions = {
  start: "five" | "one";
  othersIn?: "same-account" | "own-accounts" | "other-account";
  freshAccounts?: boolean;
  numberOverrides?: Record<string, Partial<MockNumberFields>>;
  endpointsMissing?: boolean;
  oldRelay?: boolean;
  /**
   * The relay gives every number its own daily cap (SPEC addendum 3): each number carries
   * `dailyNewChatCap` and `newChatsLeftToday`, and `numberCap` events set one number's cap.
   * Left out, the relay answers like 3.0.84, with one company cap.
   */
  perNumberCaps?: boolean;
  /**
   * The relay answers templates per number (SPEC addendum 4): the merged list carries
   * `numbers: [{connectionId, status}]` and `connectionId` returns that number's own list.
   */
  perNumberTemplates?: boolean;
  /**
   * With `perNumberTemplates`: the template names APPROVED on a number, by connection id. Other
   * templates on that number read PENDING, and an empty list gives that number no templates.
   * A number not listed has every template approved.
   */
  approvedTemplates?: Record<string, string[]>;
  /** A company-level "Quality rating is RED" banner, as the relay sends beside sending numbers. */
  redBanner?: boolean;
};

export const NUMBERS_HORIZON_WABA = "919123577651781";
export const NUMBERS_OTHER_WABA = "112233445566778";
export const NUMBERS_HIDDEN_WABA = "998877665544332";
export const NUMBERS_GOOD_ACCESS_KEY = "e2e-good-access-key";
/** The owner's four new numbers, each in its own account (SPEC addendum 1). */
export const NUMBERS_WABA_HORIZON_LAB = "1194652243121511";
export const NUMBERS_WABA_SIGNAL_AND_STORY = "4549488891980146";
export const NUMBERS_WABA_SIGNAL_STORY = "1706960850845982";
export const NUMBERS_WABA_BASHEER = "1533999798636956";
export const NUMBER_HORIZON = "+27 61 534 0627";
export const NUMBER_SIGNAL_1 = "+27 65 074 5377";
export const NUMBER_SIGNAL_2 = "+27 64 545 8994";
export const NUMBER_SIGNAL_3 = "+27 65 082 7230";
export const NUMBER_SIGNAL_4 = "+27 65 073 5194";
export const NUMBER_NOT_READY = "+27 60 123 4567";

type MockNumberFields = {
  connectionId: string;
  phoneNumberId: string;
  wabaId: string;
  displayPhoneNumber: string;
  verifiedName: string;
  quality: "GREEN" | "YELLOW" | "RED" | null;
  phoneStatus: string;
  sending: boolean;
  pauseReason: "owner" | "quality" | "meta" | "token" | "payment" | null;
  pauseDetail: string | null;
  newChatsSentToday: number;
  templatesApproved: number;
  dailyNewChatCap: number;
};
type MockNumber = MockNumberFields;

declare global {
  interface Window {
    __BUZZ_E2E_WHATSAPP_NUMBERS__?: {
      numbers: MockNumber[];
      calls: {
        available: Array<Record<string, unknown>>;
        add: Array<Record<string, unknown>>;
        remove: Array<Record<string, unknown>>;
      };
      /** Phone number ids the mock refuses to connect, to prove per-number errors. */
      failAdd: string[];
      /** Phone number ids whose template copy half fails (10 copied, 2 not). */
      failTemplateCopy: string[];
    };
  }
}

export async function installWhatsAppNumbersMock(
  page: Page,
  options: WhatsAppNumbersMockOptions,
): Promise<void> {
  await page.addInitScript(
    (seed) => {
      const base = window.__BUZZ_E2E_WHATSAPP__;
      if (!base) return;
      const clone = <T>(value: T): T => JSON.parse(JSON.stringify(value)) as T;
      const horizon: MockNumber = {
        connectionId: "e2e-conn-horizon",
        phoneNumberId: "998947009973995",
        wabaId: seed.horizonWaba,
        displayPhoneNumber: seed.numbers.horizon,
        verifiedName: "Horizon Labs",
        quality: "RED",
        phoneStatus: "CONNECTED",
        sending: false,
        pauseReason: "meta",
        pauseDetail: "Meta paused this number. Its quality rating is Red.",
        newChatsSentToday: 0,
        templatesApproved: 12,
        dailyNewChatCap: 100,
      };
      const own = seed.othersIn === "own-accounts";
      const signal = (
        index: number,
        displayPhoneNumber: string,
        today: number,
        wabaId: string,
        verifiedName: string,
      ): MockNumber => {
        const fresh = seed.freshAccounts;
        return {
          connectionId: `e2e-conn-signal-${index}`,
          phoneNumberId: `10000000000000${index}`,
          wabaId,
          displayPhoneNumber,
          verifiedName,
          quality: fresh ? null : "GREEN",
          phoneStatus: "CONNECTED",
          sending: !fresh,
          pauseReason: fresh ? "payment" : null,
          pauseDetail: fresh
            ? "Meta blocks this account until a payment method is added."
            : null,
          newChatsSentToday: fresh ? 0 : today,
          // A new account has no templates until Colony copies them.
          templatesApproved: seed.start === "five" ? 12 : 0,
          // A number added later starts at 30, one already working at the company's 100.
          dailyNewChatCap: seed.start === "five" ? 100 : 30,
        };
      };
      const sharedWaba =
        seed.othersIn === "other-account" ? seed.otherWaba : seed.horizonWaba;
      const others = [
        signal(
          1,
          seed.numbers.signal1,
          38,
          own ? seed.wabas.signalStory : sharedWaba,
          own ? "Signal Story" : "Signal Story",
        ),
        signal(
          2,
          seed.numbers.signal2,
          37,
          own ? seed.wabas.signalAndStory : sharedWaba,
          own ? "Signal and Story" : "Signal Story",
        ),
        signal(
          3,
          seed.numbers.signal3,
          36,
          own ? seed.wabas.horizonLab : sharedWaba,
          own ? "Horizon Lab" : "Signal Story",
        ),
        signal(
          4,
          seed.numbers.signal4,
          35,
          own ? seed.wabas.basheer : sharedWaba,
          own ? "Basheer" : "Signal Story",
        ),
      ];
      for (const entry of [horizon, ...others]) {
        Object.assign(entry, seed.numberOverrides[entry.connectionId] ?? {});
      }
      const notReady = {
        phoneNumberId: "100000000000099",
        displayPhoneNumber: seed.numbers.notReady,
        verifiedName: "Signal Story",
        quality: null,
        status: "PENDING",
        ready: false,
      };
      // Everything Meta shows, by account. `connectionId` is filled from what Colony has.
      const meta: Record<string, Array<Record<string, unknown>>> = {
        [seed.horizonWaba]: [
          horizon,
          ...(seed.othersIn === "same-account" ? others : []),
        ],
        [seed.otherWaba]:
          seed.othersIn === "other-account" ? [...others, notReady] : [],
      };
      if (own) {
        for (const entry of others) meta[entry.wabaId] = [entry];
      }
      const numbersState: NonNullable<Window["__BUZZ_E2E_WHATSAPP_NUMBERS__"]> =
        {
          numbers: seed.start === "five" ? [horizon, ...others] : [horizon],
          calls: { available: [], add: [], remove: [] },
          failAdd: [],
          failTemplateCopy: [],
        };
      window.__BUZZ_E2E_WHATSAPP_NUMBERS__ = numbersState;

      const fail = (message: string, status: number, code?: string) =>
        Object.assign(new Error(message), { status, code });
      const inColony = (phoneNumberId: string) =>
        numbersState.numbers.find(
          (item) => item.phoneNumberId === phoneNumberId,
        );
      const availableNumber = (entry: Record<string, unknown>) => {
        const have = inColony(String(entry.phoneNumberId));
        return {
          phoneNumberId: entry.phoneNumberId,
          displayPhoneNumber: entry.displayPhoneNumber,
          verifiedName: entry.verifiedName,
          quality: entry.quality ?? null,
          status: entry.phoneStatus ?? entry.status ?? "CONNECTED",
          ready: entry.ready === undefined ? true : entry.ready,
          connectionId: have?.connectionId ?? null,
        };
      };
      const account = (wabaId: string) => ({
        wabaId,
        numbers: (meta[wabaId] ?? []).map(availableNumber),
      });
      const connectedWabas = () => [
        ...new Set(numbersState.numbers.map((item) => item.wabaId)),
      ];
      const numberFor = (waId: string) => {
        const order = ["27725551188", "27821237135"];
        const preferred = order.includes(waId) ? 0 : undefined;
        const sendable = numbersState.numbers.filter(
          (item) => item.displayPhoneNumber !== seed.numbers.horizon,
        );
        const pool = sendable.length ? sendable : numbersState.numbers;
        if (!pool.length) return null;
        const index =
          preferred ??
          Math.abs(
            [...waId].reduce((total, char) => total + char.charCodeAt(0), 0),
          ) % pool.length;
        return pool[index] ?? null;
      };
      const withNumber = <T extends { waId?: unknown }>(contact: T) => {
        if (seed.oldRelay) return contact;
        const owner = numberFor(String(contact.waId));
        return {
          ...contact,
          numberId: owner?.connectionId ?? null,
          fromNumber: owner?.displayPhoneNumber ?? null,
        };
      };

      const redBanner = {
        pauseReason: "Quality rating is RED. Sending stopped.",
        issues: [
          {
            code: "quality_red",
            message: "Quality rating is RED. Sending stopped.",
            at: "2026-11-30T08:00:00Z",
          },
        ],
        sendHealth: {
          code: "quality_red",
          message: "Meta's rating follows how people reacted to your messages.",
          banner:
            "WhatsApp is not sending. Meta rates this number's quality as low (RED).",
          fixSteps: ["Open WhatsApp Manager, then Phone numbers."],
          fixUrl: null,
          at: null,
          paused: true,
          resumeRequestedAt: null,
          waitingCount: 0,
        },
      };

      window.__BUZZ_E2E_WHATSAPP__ = async (request) => {
        const missing = seed.endpointsMissing || seed.oldRelay;
        if (request.action === "post") {
          const path = request.path ?? "";
          const body = request.body ?? {};
          if (path.startsWith("/api/whatsapp/numbers/")) {
            if (missing) throw fail("Not found", 404);
            if (path.endsWith("/available")) {
              numbersState.calls.available.push(clone(body));
              const wabaIds: string[] = Array.isArray(body.wabaIds)
                ? body.wabaIds.map(String)
                : typeof body.wabaId === "string"
                  ? [body.wabaId]
                  : [];
              if (wabaIds.length === 0) {
                return { accounts: connectedWabas().map(account) };
              }
              const ownVisible = Object.values(seed.wabas) as string[];
              for (const wabaId of wabaIds) {
                const visible =
                  connectedWabas().includes(wabaId) ||
                  (seed.othersIn === "own-accounts" &&
                    ownVisible.includes(wabaId)) ||
                  (wabaId === seed.otherWaba &&
                    seed.othersIn === "other-account" &&
                    body.accessToken === seed.goodAccessKey);
                if (!visible) {
                  throw fail(
                    "Graph refused that WhatsApp account.",
                    400,
                    "whatsapp_waba_not_visible",
                  );
                }
              }
              return { accounts: wabaIds.map(account) };
            }
            if (path.endsWith("/add")) {
              numbersState.calls.add.push(clone(body));
              const wabaId = String(body.wabaId ?? "");
              const ids = Array.isArray(body.phoneNumberIds)
                ? body.phoneNumberIds.map(String)
                : [];
              const results = ids.map((phoneNumberId) => {
                const entry = (meta[wabaId] ?? []).find(
                  (item) => item.phoneNumberId === phoneNumberId,
                );
                if (
                  !entry ||
                  entry.ready === false ||
                  numbersState.failAdd.includes(phoneNumberId)
                ) {
                  return {
                    phoneNumberId,
                    ok: false,
                    code: "whatsapp_number_not_connectable",
                    message:
                      "Meta would not connect this number. Finish its setup in Meta, then try again.",
                  };
                }
                const added = entry as unknown as MockNumber;
                // A new account has no templates: Colony copies the first number's.
                const copyHalfFails =
                  numbersState.failTemplateCopy.includes(phoneNumberId);
                const templatesCopied =
                  added.templatesApproved === 0 ? (copyHalfFails ? 10 : 12) : 0;
                const templatesFailed =
                  added.templatesApproved === 0 && copyHalfFails ? 2 : 0;
                if (!inColony(phoneNumberId)) {
                  added.templatesApproved += templatesCopied;
                  numbersState.numbers.push(added);
                }
                return {
                  phoneNumberId,
                  ok: true,
                  connectionId: added.connectionId,
                  templatesCopied,
                  templatesFailed,
                };
              });
              return { results };
            }
            if (path.endsWith("/remove")) {
              numbersState.calls.remove.push(clone(body));
              numbersState.numbers = numbersState.numbers.filter(
                (item) => item.connectionId !== body.connectionId,
              );
              return { ok: true };
            }
            throw fail("Not found", 404);
          }
          const result = (await base(request)) as Record<string, unknown>;
          if (path !== "/api/whatsapp/query") return result;
          switch (body.what) {
            case "status": {
              if (seed.oldRelay || result.connected !== true) return result;
              const list = numbersState.numbers;
              const first = list.find((item) => item.sending) ?? list[0];
              const total = list.reduce(
                (sum, item) => sum + item.newChatsSentToday,
                0,
              );
              return {
                ...result,
                connectionId: first?.connectionId ?? result.connectionId,
                displayPhoneNumber:
                  first?.displayPhoneNumber ?? result.displayPhoneNumber,
                verifiedName: first?.verifiedName ?? result.verifiedName,
                quality: first?.quality ?? null,
                dailyNewChatCap: seed.perNumberCaps
                  ? list
                      .filter((item) => item.sending)
                      .reduce((sum, item) => sum + item.dailyNewChatCap, 0)
                  : seed.start === "five"
                    ? 500
                    : result.dailyNewChatCap,
                newChatsSentToday: total,
                sendingPaused:
                  result.sendingPaused === true ||
                  !list.some((item) => item.sending),
                ...(seed.redBanner ? redBanner : {}),
                numbers: clone(list).map((item) => {
                  const { phoneNumberId: _phone, ...rest } = item;
                  if (!seed.perNumberCaps) {
                    const { dailyNewChatCap: _cap, ...older } = rest;
                    return older;
                  }
                  return {
                    ...rest,
                    newChatsLeftToday: Math.max(
                      0,
                      item.dailyNewChatCap - item.newChatsSentToday,
                    ),
                  };
                }),
              };
            }
            case "templates": {
              if (!seed.perNumberTemplates) return result;
              const merged = Array.isArray(result.templates)
                ? (result.templates as Array<Record<string, unknown>>)
                : [];
              const statusOn = (
                connectionId: string,
                template: Record<string, unknown>,
              ) => {
                const approved = seed.approvedTemplates[connectionId];
                if (!approved) return String(template.status);
                return approved.includes(String(template.name))
                  ? "APPROVED"
                  : "PENDING";
              };
              if (typeof body.connectionId === "string") {
                const connectionId = body.connectionId;
                const approved = seed.approvedTemplates[connectionId];
                if (approved && approved.length === 0) return { templates: [] };
                return {
                  templates: merged.map((template) => ({
                    ...template,
                    status: statusOn(connectionId, template),
                  })),
                };
              }
              return {
                templates: merged.map((template) => ({
                  ...template,
                  numbers: numbersState.numbers.map((item) => ({
                    connectionId: item.connectionId,
                    status: statusOn(item.connectionId, template),
                  })),
                })),
              };
            }
            case "contacts":
            case "inbox":
              return {
                ...result,
                contacts: Array.isArray(result.contacts)
                  ? result.contacts.map(withNumber)
                  : result.contacts,
              };
            case "thread": {
              const thread = result as { contact?: { waId?: unknown } | null };
              return thread.contact
                ? { ...result, contact: withNumber(thread.contact) }
                : result;
            }
            default:
              return result;
          }
        }

        const outcome = await base(request);
        const body = request.body ?? {};
        if (request.kind === 47051 && seed.perNumberCaps) {
          const one = body.numberCap as
            | { connectionId?: unknown; dailyNewChatCap?: unknown }
            | undefined;
          if (one && typeof one.dailyNewChatCap === "number") {
            const target = numbersState.numbers.find(
              (item) => item.connectionId === one.connectionId,
            );
            if (target) target.dailyNewChatCap = one.dailyNewChatCap;
          }
          // The legacy company field sets the cap on every number.
          if (typeof body.dailyNewChatCap === "number") {
            for (const item of numbersState.numbers) {
              item.dailyNewChatCap = body.dailyNewChatCap;
            }
          }
        }
        if (request.kind === 47051 && typeof body.numberPause === "object") {
          const pause = body.numberPause as {
            connectionId?: unknown;
            paused?: unknown;
          };
          const target = numbersState.numbers.find(
            (item) => item.connectionId === pause.connectionId,
          );
          if (target && pause.paused === true) {
            target.sending = false;
            target.pauseReason = "owner";
            target.pauseDetail = null;
          } else if (target && pause.paused === false) {
            if (target.pauseReason === "owner") {
              target.sending = true;
              target.pauseReason = null;
            }
          }
        }
        return outcome;
      };
    },
    {
      start: options.start,
      othersIn: options.othersIn ?? "own-accounts",
      endpointsMissing: options.endpointsMissing === true,
      oldRelay: options.oldRelay === true,
      horizonWaba: NUMBERS_HORIZON_WABA,
      otherWaba: NUMBERS_OTHER_WABA,
      goodAccessKey: NUMBERS_GOOD_ACCESS_KEY,
      wabas: {
        horizonLab: NUMBERS_WABA_HORIZON_LAB,
        signalAndStory: NUMBERS_WABA_SIGNAL_AND_STORY,
        signalStory: NUMBERS_WABA_SIGNAL_STORY,
        basheer: NUMBERS_WABA_BASHEER,
      },
      freshAccounts: options.freshAccounts === true,
      perNumberCaps: options.perNumberCaps === true,
      perNumberTemplates: options.perNumberTemplates === true,
      approvedTemplates: options.approvedTemplates ?? {},
      redBanner: options.redBanner === true,
      numberOverrides: options.numberOverrides ?? {},
      numbers: {
        horizon: NUMBER_HORIZON,
        signal1: NUMBER_SIGNAL_1,
        signal2: NUMBER_SIGNAL_2,
        signal3: NUMBER_SIGNAL_3,
        signal4: NUMBER_SIGNAL_4,
        notReady: NUMBER_NOT_READY,
      },
    },
  );
}
