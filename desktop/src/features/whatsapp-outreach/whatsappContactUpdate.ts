import { useQueryClient } from "@tanstack/react-query";
import { useCallback } from "react";

import { useIdentityQuery } from "@/shared/api/hooks";
import { KIND_WHATSAPP_CONTACT_UPDATE } from "@/shared/constants/kinds";
import {
  applyContactUpdate,
  moveStageCount,
  replaceContact,
  type WhatsAppContactUpdate,
} from "./whatsappContactOptimistic";
import {
  publishWhatsAppCommand,
  type WhatsAppContactLoad,
} from "./whatsappOutreachApi";
import type { WhatsAppStageCounts } from "./whatsappOutreachModels";
import {
  useWhatsAppRelayUrl,
  whatsappOutreachQueryKeys,
} from "./whatsappOutreachQueries";

/**
 * Changes one contact (event 47052) and shows the result at once. The contact list and the
 * stage counts are updated before the relay is asked, so a dropped card is already in its new
 * column when the drop ends. If the relay refuses, or `before` fails, the contact goes back to
 * what it was and the error is thrown for the caller to say in one line. When the relay has
 * accepted, the lists are read again in the background: nothing waits for that.
 *
 * `before` runs after the screen has changed and before the relay is asked (booking a call
 * records its milestone first).
 */
export function useWhatsAppContactUpdate() {
  const relayUrl = useWhatsAppRelayUrl();
  const queryClient = useQueryClient();
  const selfPubkey = useIdentityQuery().data?.pubkey?.toLowerCase() ?? null;
  return useCallback(
    async (
      waId: string,
      update: WhatsAppContactUpdate,
      before?: () => Promise<void>,
    ) => {
      if (!relayUrl) throw new Error("The active community relay is missing.");
      const contactsKey = whatsappOutreachQueryKeys.contacts(relayUrl);
      const countsKey = whatsappOutreachQueryKeys.contactCounts(relayUrl);
      const now = new Date();
      const context = {
        selfPubkey,
        nowIso: now.toISOString(),
        nowSeconds: Math.floor(now.getTime() / 1000),
      };
      // A read that is already on its way would answer with the old list and undo the change.
      void queryClient.cancelQueries({ queryKey: contactsKey });
      const contactsBefore =
        queryClient.getQueryData<WhatsAppContactLoad>(contactsKey);
      const countsBefore = queryClient.getQueryData<WhatsAppStageCounts | null>(
        countsKey,
      );
      const original = contactsBefore?.find((contact) => contact.waId === waId);
      if (contactsBefore && original) {
        queryClient.setQueryData<WhatsAppContactLoad>(
          contactsKey,
          replaceContact(contactsBefore, waId, (contact) =>
            applyContactUpdate(contact, update, context),
          ),
        );
        if (update.stage) {
          queryClient.setQueryData<WhatsAppStageCounts | null | undefined>(
            countsKey,
            moveStageCount(countsBefore, original.stage, update.stage),
          );
        }
      }
      try {
        await before?.();
        await publishWhatsAppCommand(KIND_WHATSAPP_CONTACT_UPDATE, {
          v: 1,
          waId,
          ...update,
        });
      } catch (cause) {
        // Only this contact goes back: another change made meanwhile stays.
        if (original) {
          queryClient.setQueryData<WhatsAppContactLoad | undefined>(
            contactsKey,
            (current) =>
              current ? replaceContact(current, waId, () => original) : current,
          );
          queryClient.setQueryData(countsKey, countsBefore);
        }
        void queryClient.invalidateQueries({
          queryKey: whatsappOutreachQueryKeys.all,
        });
        throw cause;
      }
      void queryClient.invalidateQueries({
        queryKey: whatsappOutreachQueryKeys.all,
      });
    },
    [queryClient, relayUrl, selfPubkey],
  );
}
