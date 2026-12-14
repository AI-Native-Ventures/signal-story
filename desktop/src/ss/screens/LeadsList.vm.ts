/** The stages of the lead pipeline, as the filter chips list them. `all` is every lead. */
export type LeadStageId =
  | "all"
  | "notContacted"
  | "offerSent"
  | "saidBuildIt"
  | "previewSent"
  | "withEntrepreneur"
  | "paying"
  | "lost";

/** Where a lead is on WhatsApp. */
export type LeadWhatsappStatus = "replied" | "sent" | "inBatch" | "optedOut";

/** What the row's one button does: open the chat, view the batch it is in, open the client, or review the lead. */
export type LeadRowAction = "chat" | "batch" | "client" | "review";

export type LeadRowVm = {
  id: string;
  /** Two letters in the square avatar. */
  initials: string;
  name: string;
  location: string;
  contactName?: string;
  phone: string;
  stage: Exclude<LeadStageId, "all">;
  /** The monthly plan in rand, or null while none is set. */
  planMonth: number | null;
  /** Where the lead is on WhatsApp, or none while nothing has been sent and it is in no list. */
  whatsapp: LeadWhatsappStatus | null;
  /** What happens next, or null when nothing does. */
  nextStep: string | null;
  /**
   * The row's one button. The screen only draws what is given: the rule that picks it is the server's (the board does not
   * follow one rule from the WhatsApp status alone, so it is not derived here).
   */
  action: LeadRowAction;
};

/** The Leads list screen's view model. */
export type LeadsListVm = {
  /** The stage chip that is on. */
  stage: LeadStageId;
  /** How many leads each chip holds. */
  stageCounts: Record<LeadStageId, number>;
  search: string;
  /** The chosen value of each filter, or none for "Any ...". */
  filters: { whatsapp?: string; campaign?: string; location?: string };
  /** The red count on "Needs a person" in the nav. */
  needsAPerson?: number;
  rows: LeadRowVm[];
  page: {
    /** 1-based position of the first and last row on this page, and the number of leads in all. */
    from: number;
    to: number;
    total: number;
    hasPrevious: boolean;
    hasNext: boolean;
  };
};
