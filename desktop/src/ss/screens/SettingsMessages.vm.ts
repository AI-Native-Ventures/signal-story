export type TemplateKind = "marketing" | "utility" | "signInCode";
export type TemplateMeta = "approved" | "inReview" | "rejected";

/** One WhatsApp message template and where Meta's review of it stands. */
export type MessageTemplate = {
  id: string;
  name: string;
  kind: TemplateKind;
  meta: TemplateMeta;
};

export type ReadChatsIn = "englishWithOriginal" | "originalOnly";

/** The Settings, Messages screen's view model. Times are "HH:MM" in Africa/Johannesburg. */
export type SettingsMessagesVm = {
  /** The unsaved bar shows on first paint (the board draws it). It also shows after any edit. */
  unsaved?: boolean;
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  templates: MessageTemplate[];
  english: boolean;
  french: boolean;
  /** "5 of 7 WhatsApp templates approved in French". */
  frenchApproved: number;
  frenchTotal: number;
  readChatsIn: ReadChatsIn;
  maxNoticesPerDay: number;
  /** No notices from here until `quietEnd`. */
  quietStart: string;
  quietEnd: string;
  chatStaysInApp: boolean;
  /**
   * The stop words the admin's list holds (the board shows the five defaults: Stop, Unsubscribe, Remove me, Yeka,
   * Emisa). The server adds this list to Colony's reviewed rules and never replaces them, so a word cannot be removed
   * here: the chips have no remove control. Save sends the whole list.
   */
  stopWords: string[];
  /** Shows the "Add a word" field under the chips. The board draws the chips only, so its fixture leaves it off. */
  stopWordsEditable?: boolean;
};

/** What changed: only the fields the person edited, with parsed values. */
export type SettingsMessagesPatch = {
  english?: boolean;
  french?: boolean;
  readChatsIn?: ReadChatsIn;
  maxNoticesPerDay?: number;
  quietStart?: string;
  chatStaysInApp?: boolean;
  stopWords?: string[];
};
