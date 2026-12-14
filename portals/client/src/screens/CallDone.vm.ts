import type { ChatVm } from "./CallBack.vm.ts";

/**
 * client/CallDone: the assistant passed the question on, and a person will answer in this same chat.
 * Wiring note for P3-T54: the three chat screens share `ChatVm`; `handedOff` is required here and absent on
 * CallBackVm, and ChatPersonVm requires `person` instead. The data layer maps its chat state onto these three.
 */
export type CallDoneVm = ChatVm & {
  /** Set once the chat is handed to a person. The card under the thread names her. */
  handedOff: {
    /** Her first name, for example "Lerato". */
    firstName: string;
  };
  /** Where "Back to my website" goes. */
  websiteHref: string;
};
