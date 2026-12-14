import type { ClientLanguage } from "./Account.vm.ts";

/** The Language screen's view model. */
export type LanguageVm = {
  /** The business, the grey name in the top bar. */
  businessName: string;
  /** The language the app and the messages use now. */
  language: ClientLanguage;
};
