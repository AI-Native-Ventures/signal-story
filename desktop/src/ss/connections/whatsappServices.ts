import { t } from "@signal-story/i18n";
import type {
  WhatsAppAddResult,
  WhatsAppAvailableAccount,
} from "@/features/whatsapp-outreach/whatsappNumbers";
import {
  addWhatsAppNumbers,
  loadAvailableWhatsAppNumbers,
} from "@/features/whatsapp-outreach/whatsappNumbersApi.ts";
import { loadWhatsAppStatus } from "@/features/whatsapp-outreach/whatsappOutreachApi.ts";
import type { WhatsAppStatus } from "@/features/whatsapp-outreach/whatsappOutreachModels";
import { digitsOf, type VerifyDraft } from "../screens/ConnWhatsAppAdd.vm.ts";
import type {
  ConnectionsApi,
  WhatsAppAdded,
  WhatsAppOverview,
} from "./ConnectionsServices.tsx";

// The WhatsApp half of the connection services: Colony's own number endpoints (`/api/whatsapp/*`, signed as the person
// with NIP-98 and answered only to an owner or admin) and the one Signal Story route that links a number
// (`POST /api/ss/connections/whatsapp_business`, config.connection_id, no key). The two restyled pages read and write
// through this and never talk to Colony directly. Nothing here holds a token: Colony keeps them sealed.

/** The Colony calls the binding makes. The app passes Colony's real ones (the defaults); tests pass fakes. */
export type ColonyWhatsApp = {
  status(relayUrl: string): Promise<WhatsAppStatus>;
  available(relayUrl: string): Promise<readonly WhatsAppAvailableAccount[]>;
  add(
    relayUrl: string,
    input: { wabaId: string; phoneNumberIds: readonly string[] },
  ): Promise<readonly WhatsAppAddResult[]>;
};

const REAL_COLONY: ColonyWhatsApp = {
  status: (relayUrl) => loadWhatsAppStatus(relayUrl),
  available: (relayUrl) => loadAvailableWhatsAppNumbers(relayUrl),
  add: (relayUrl, input) => addWhatsAppNumbers(relayUrl, input),
};

export type WhatsAppBindingDeps = {
  /** Colony's relay (the address its signed `/api/whatsapp/*` calls go to), `wss://` or `https://`. */
  relayUrl: () => string | null | undefined;
  /**
   * Where Meta reaches this relay, with no trailing slash: `https://api.canary.signalstory.co.za`. The app passes the same
   * relay address its Signal Story calls go to (`ssApiBase`), read when a number is added.
   */
  publicOrigin: string | (() => string | Promise<string>);
  /** Signal Story's own link route (`ssApi.linkWhatsapp`): stores `config.connection_id` for the connection. */
  linkConnection: (connectionId: string) => Promise<void>;
  colony?: ColonyWhatsApp;
};

/** The address Meta posts events for one number to: `{origin}/hooks/whatsapp/{connectionId}`. */
export function webhookUrlFor(
  publicOrigin: string,
  connectionId: string,
): string {
  return `${publicOrigin.replace(/\/+$/u, "")}/hooks/whatsapp/${encodeURIComponent(connectionId)}`;
}

/** The relay's own words for a refusal, or the fallback when it sent none. */
function wordsOf(error: unknown, fallback: string): string {
  return error instanceof Error && error.message.trim()
    ? error.message
    : fallback;
}

function overviewFrom(status: WhatsAppStatus): WhatsAppOverview {
  return {
    numbers: status.numbers.map((number) => ({
      id: number.connectionId,
      verifiedName: number.verifiedName ?? number.displayPhoneNumber ?? "",
      quality: (number.quality ?? "unknown").toUpperCase(),
      dailyNewChatCap: number.dailyNewChatCap ?? status.dailyNewChatCap,
      sentToday: number.newChatsSentToday,
    })),
    newChatsPerDay: String(status.dailyNewChatCap),
  };
}

/**
 * The WhatsApp calls of `ConnectionsApi`, over Colony's endpoints.
 *
 * `requestWhatsappCode` is the Add page's "Send the code". Colony has no request-the-code call (Meta sends the code from
 * its own number setup), so the step does what can be done from here: it finds the typed number among the numbers Meta
 * lists for the WhatsApp accounts Colony already uses, adds it to Colony (`/api/whatsapp/numbers/add`), and links it to
 * Signal Story (`linkConnection`). A number that is not in Meta's list is refused in words, with nothing added.
 */
export function createWhatsAppApi(
  deps: WhatsAppBindingDeps,
): Required<Pick<ConnectionsApi, "whatsappOverview" | "requestWhatsappCode">> {
  const colony = deps.colony ?? REAL_COLONY;
  const relay = (): string => {
    const url = deps.relayUrl();
    if (!url) throw new Error(t("connWhatsappAdd.error.noRelay"));
    return url;
  };

  async function addNumber(draft: VerifyDraft): Promise<WhatsAppAdded> {
    const url = relay();
    const wanted = digitsOf(draft.number);
    let accounts: readonly WhatsAppAvailableAccount[];
    try {
      accounts = await colony.available(url);
    } catch (error) {
      throw new Error(wordsOf(error, t("connWhatsappAdd.error.listFailed")));
    }
    let found:
      | { wabaId: string; number: WhatsAppAvailableAccount["numbers"][number] }
      | undefined;
    for (const account of accounts) {
      for (const number of account.numbers) {
        if (digitsOf(number.displayPhoneNumber) === wanted) {
          found = { wabaId: account.wabaId, number };
        }
      }
    }
    if (!found) throw new Error(t("connWhatsappAdd.error.notInMeta"));

    let connectionId = found.number.connectionId;
    if (!connectionId) {
      if (!found.number.ready)
        throw new Error(t("connWhatsappAdd.error.notReady"));
      let results: readonly WhatsAppAddResult[];
      try {
        results = await colony.add(url, {
          wabaId: found.wabaId,
          phoneNumberIds: [found.number.phoneNumberId],
        });
      } catch (error) {
        throw new Error(wordsOf(error, t("connWhatsappAdd.error.addFailed")));
      }
      const result = results.find(
        (r) => r.phoneNumberId === found.number.phoneNumberId,
      );
      if (!result?.ok || !result.connectionId) {
        throw new Error(
          result?.message?.trim() || t("connWhatsappAdd.error.addFailed"),
        );
      }
      connectionId = result.connectionId;
    }
    try {
      await deps.linkConnection(connectionId);
    } catch (error) {
      throw new Error(wordsOf(error, t("connWhatsappAdd.error.linkFailed")));
    }
    let origin: string;
    try {
      origin =
        typeof deps.publicOrigin === "function"
          ? await deps.publicOrigin()
          : deps.publicOrigin;
    } catch {
      throw new Error(t("connWhatsappAdd.error.noRelay"));
    }
    return { connectionId, webhookUrl: webhookUrlFor(origin, connectionId) };
  }

  return {
    async whatsappOverview() {
      return overviewFrom(await colony.status(relay()));
    },
    requestWhatsappCode: addNumber,
  };
}
