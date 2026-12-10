import { createContext, type ReactNode, useContext } from "react";
import type { ConnectionRowLike } from "../screens/ConnDetail.vm.ts";
import type { VerifyDraft } from "../screens/ConnWhatsAppAdd.vm.ts";

/** `GET /api/ss/connections`, as far as the connection pages read it. */
export type ConnectionsListResponse = {
  rows: ConnectionRowLike[];
};

/** One of Colony's WhatsApp numbers, as the WhatsApp page lists it. The app maps Colony's own number record to this. */
export type WhatsAppNumberData = {
  /** Colony's connection id (the one in the webhook address). */
  id: string;
  /** The name people see on WhatsApp (Meta's verified name). */
  verifiedName: string;
  /** Meta's quality word: GREEN, YELLOW, RED or UNKNOWN. */
  quality: string;
  /** The most new chats we start from it a day. */
  dailyNewChatCap: number;
  sentToday: number;
};

/** A number that was added to Colony and linked here. */
export type WhatsAppAdded = {
  /** Colony's connection id (the one in the webhook address). */
  connectionId: string;
  /** The address to paste into Meta's webhook settings for this number. */
  webhookUrl: string;
};

/** What the WhatsApp page reads from Colony besides the relay's connection row. */
export type WhatsAppOverview = {
  numbers: WhatsAppNumberData[];
  /** Whole minutes since the last message came in, or `undefined` when none has. */
  lastMessageMinutesAgo?: number;
  /** The new chats Meta allows a day, once Meta's figure is known. */
  newChatsPerDay?: string;
};

/** The relay calls the connection pages make. The app wires these to `ssApi` (signed requests); tests pass fakes. */
export type ConnectionsApi = {
  /** `GET /api/ss/connections`. */
  list(): Promise<ConnectionsListResponse>;
  /** Colony's WhatsApp numbers, quality, caps and the last message in (`/api/whatsapp`). */
  whatsappOverview?(): Promise<WhatsAppOverview>;
  /**
   * "Send the code" on the Add page: adds the typed number to Colony and links it to Signal Story (see
   * `createWhatsAppApi`). Resolves with the new connection and the webhook address to give Meta; rejects with the
   * reason in words.
   */
  requestWhatsappCode?(draft: VerifyDraft): Promise<WhatsAppAdded>;
  /** Sends the test message from the first number. */
  sendWhatsappTest?(): Promise<void>;
};

/**
 * What the connection pages need from the app: the relay calls and a way to open an address in the browser. The app shell
 * wraps the routes in `ConnectionsServicesProvider` once sign-in has produced them; the routes read them here and so
 * never import the sign-in or the Tauri bridge themselves.
 */
export type ConnectionsServices = {
  api: ConnectionsApi;
  /** Opens an address in the system browser. */
  openExternal?: (url: string) => void;
};

const Services = createContext<ConnectionsServices | undefined>(undefined);

export function ConnectionsServicesProvider({
  value,
  children,
}: {
  value: ConnectionsServices;
  children: ReactNode;
}) {
  return <Services.Provider value={value}>{children}</Services.Provider>;
}

/** The services, or `undefined` when no provider is above (a route opened before sign-in). */
export function useConnectionsServices(): ConnectionsServices | undefined {
  return useContext(Services);
}
