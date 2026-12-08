import { postWhatsAppJson } from "./whatsappOutreachApi";
import {
  parseWhatsAppAddResults,
  parseWhatsAppAvailableAccounts,
  type WhatsAppAddResult,
  type WhatsAppAvailableAccount,
} from "./whatsappNumbers";

const AVAILABLE_PATH = "/api/whatsapp/numbers/available";
const ADD_PATH = "/api/whatsapp/numbers/add";
const REMOVE_PATH = "/api/whatsapp/numbers/remove";

type Dependencies = Parameters<typeof postWhatsAppJson>[3];

/**
 * Lists the numbers Meta shows for the WhatsApp accounts Colony already uses, or for the
 * accounts given by id (one call can list several). An access key is only sent when the
 * person typed one for those accounts; the relay never echoes it back.
 */
export async function loadAvailableWhatsAppNumbers(
  relayUrl: string,
  input: { wabaIds?: readonly string[]; accessToken?: string } = {},
  dependencies?: Dependencies,
): Promise<readonly WhatsAppAvailableAccount[]> {
  const body: Record<string, unknown> = {};
  if (input.wabaIds?.length) {
    body.wabaIds = input.wabaIds;
    if (input.accessToken) body.accessToken = input.accessToken;
  }
  return parseWhatsAppAvailableAccounts(
    await postWhatsAppJson(relayUrl, AVAILABLE_PATH, body, dependencies),
  );
}

/** Connects the chosen numbers of one account. Each number answers for itself. */
export async function addWhatsAppNumbers(
  relayUrl: string,
  input: {
    wabaId: string;
    phoneNumberIds: readonly string[];
    accessToken?: string;
  },
  dependencies?: Dependencies,
): Promise<readonly WhatsAppAddResult[]> {
  const body: Record<string, unknown> = {
    wabaId: input.wabaId,
    phoneNumberIds: input.phoneNumberIds,
  };
  if (input.accessToken) body.accessToken = input.accessToken;
  return parseWhatsAppAddResults(
    await postWhatsAppJson(relayUrl, ADD_PATH, body, dependencies),
  );
}

/** Removes one number from Colony. Chats and history stay. */
export async function removeWhatsAppNumber(
  relayUrl: string,
  connectionId: string,
  dependencies?: Dependencies,
): Promise<void> {
  await postWhatsAppJson(relayUrl, REMOVE_PATH, { connectionId }, dependencies);
}
