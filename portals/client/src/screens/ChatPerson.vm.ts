import type { ChatVm } from "./CallBack.vm.ts";

/**
 * client/ChatPerson: a person at Signal Story is writing in the chat.
 * Wiring note for P3-T54: `person` is required here and absent on CallBackVm; CallDoneVm requires `handedOff`
 * instead. The data layer maps its chat state onto these three shapes over one shared `ChatVm`.
 */
export type ChatPersonVm = ChatVm & {
  /** Set while a person has the chat. The header names her instead of the assistant. */
  person: {
    /** Two letters for the round picture, for example "LK". */
    initials: string;
    /** Her first name, for example "Lerato". */
    firstName: string;
  };
  /** Where "Ok, let me start" goes (the plans screen). Left out, the button is not drawn. */
  startHref?: string;
};
