/** The seven fields of the Add lead form. */
export type AddLeadDraft = {
  businessName: string;
  contactName: string;
  whatsapp: string;
  email: string;
  website: string;
  industry: string;
  location: string;
};

/**
 * The Add lead screen's view model. `duplicate` is set when the business is already in Leads: the screen then shows
 * the notice with a link to the existing record and does not let the lead be added.
 */
export type AddLeadVm = {
  draft: AddLeadDraft;
  /** The red count on "Needs a person" in the nav. */
  needsAPerson?: number;
  duplicate?: { id: string };
  /** Why the add was refused (a field the server turned away, or the server was not reached), in words. */
  error?: string;
};
