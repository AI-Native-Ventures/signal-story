import { useCallback, useRef } from "react";
import { toast } from "sonner";

import { useAppNavigation } from "@/app/navigation/useAppNavigation";
import { useOpenDmMutation } from "@/features/channels/hooks";
import type { FunctionId } from "@/features/cofounder/cofounderRecords";
import { FUNCTION_DETAILS } from "@/features/cofounder/functions";

/**
 * Opens the direct chat with a company part's head, the same way the Chats menu
 * opens a teammate: find or start the DM, then show it. A failure is said out
 * loud and the press can simply be tried again.
 */
export function useCompanyMapHeadChat() {
  const openDm = useOpenDmMutation();
  const { goChannel } = useAppNavigation();
  const mutateAsync = openDm.mutateAsync;
  const openingRef = useRef(false);

  return useCallback(
    async (functionId: FunctionId, headPubkey: string) => {
      if (openingRef.current) return;
      openingRef.current = true;
      try {
        const channel = await mutateAsync({ pubkeys: [headPubkey] });
        await goChannel(channel.id);
      } catch {
        toast.error(
          `The chat with the head of ${FUNCTION_DETAILS[functionId].name} could not be opened. Try again.`,
        );
      } finally {
        openingRef.current = false;
      }
    },
    [goChannel, mutateAsync],
  );
}
