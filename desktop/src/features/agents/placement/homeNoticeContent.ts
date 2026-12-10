import {
  FREE_AI_BUSY_MESSAGE,
  MAC_OFF_ACTION,
  MOVE_TO_MAC_ACTION,
  OUT_OF_CREDIT_MESSAGE,
  TOP_UP_ACTION,
  TRY_AGAIN_ACTION,
  macOffMessage,
  startFailureMessage,
} from "./placementCopy";
import type { HomeNoticeKind } from "./homeNoticeModel";

export type HomeNoticeAction = {
  label: string;
  onClick: () => void;
  primary?: boolean;
};

/** The text and actions of one card, from the exact copy. */
function topUpActions(topUp: (() => void) | undefined): HomeNoticeAction[] {
  return topUp ? [{ label: TOP_UP_ACTION, onClick: topUp, primary: true }] : [];
}

export function homeNoticeContent(
  kind: HomeNoticeKind,
  name: string,
  handlers: {
    moveToCloud: () => void;
    moveToMac: () => void;
    retry: () => void;
    /** Omitted when this build has no way to add credit; the action is then left out. */
    topUp?: () => void;
  },
): { message: string; actions: HomeNoticeAction[] } {
  switch (kind) {
    case "macOff":
      return {
        message: macOffMessage(name),
        actions: [
          {
            label: MAC_OFF_ACTION,
            onClick: handlers.moveToCloud,
            primary: true,
          },
        ],
      };
    case "outOfCredit":
      return {
        message: OUT_OF_CREDIT_MESSAGE,
        actions: [
          ...topUpActions(handlers.topUp),
          { label: MOVE_TO_MAC_ACTION, onClick: handlers.moveToMac },
        ],
      };
    case "freeAiBusy":
      return {
        message: FREE_AI_BUSY_MESSAGE,
        actions: [
          ...topUpActions(handlers.topUp),
          { label: MOVE_TO_MAC_ACTION, onClick: handlers.moveToMac },
        ],
      };
    case "startFailure":
      return {
        message: startFailureMessage(name),
        actions: [
          { label: TRY_AGAIN_ACTION, onClick: handlers.retry, primary: true },
          { label: MOVE_TO_MAC_ACTION, onClick: handlers.moveToMac },
        ],
      };
  }
}
