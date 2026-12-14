/** The add-ons a plan can take. The words of each come from the screen's own copy file, keyed by this id. */
export type AddOnKind =
  | "posting"
  | "google"
  | "whatsapp"
  | "orders"
  | "support";

export type AddOnRow = {
  id: AddOnKind;
  /** The monthly price in cents, ready-made by the server. */
  priceCents: number;
  /** Draws the "For food businesses" tag (Menu and WhatsApp orders). The server only lists it for a food business. */
  foodOnly?: boolean;
  /** Already on the plan: the Add button is not drawn (gap G6; taking one off is not built, the owner talks to us). */
  bought?: boolean;
};

/** The Add more screen's view model: the add-ons on offer, in the order to show them. */
export type AddOnsVm = {
  /** The business, the grey name in the top bar. */
  businessName: string;
  addOns: readonly AddOnRow[];
};
