/** The things the owner can be told about on WhatsApp. */
export type NoticeTopic = "messages" | "posts" | "payments" | "changes";

/** The languages the app and the messages come in. */
export type ClientLanguage = "en" | "fr";

/** The My account screen's view model. */
export type AccountVm = {
  /** The business, the grey name in the top bar and the first words under the title. */
  businessName: string;
  /** The owner's number, as written on the board (for example "082 555 0142"). */
  phone: string;
  /** How many people other than the owner can sign in. */
  otherPeople: number;
  /** Which notices are on. Shown as a sentence on the Notices row. */
  notices: Record<NoticeTopic, boolean>;
  language: ClientLanguage;
};
