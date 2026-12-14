/**
 * What the confirm screen is for: one of the add-ons, or the upgrade to the R1,500 plan (gap G3: the upgrade has no board
 * of its own, it reuses this screen with its own copy keys).
 */
export type AddConfirmKind =
  | "posting"
  | "google"
  | "whatsapp"
  | "orders"
  | "support"
  | "upgrade";

/**
 * The confirm screen's view model. Every amount is whole cents, worked out by the server (the part month, the extra a
 * month, the new total); the screen only shows them. Dates arrive written out, in Africa/Johannesburg.
 */
export type AddConfirmVm = {
  /** The business, the grey name in the top bar. */
  businessName: string;
  addOn: AddConfirmKind;
  /** What is charged today, for the days left until the next payment day. */
  todayCents: number;
  /** The days that today's payment covers, for example "8 to 25 December". */
  rangeLabel: string;
  /** The next payment day, for example "25 December". */
  fromLabel: string;
  /** How much more the owner pays each month from that day. */
  extraMonthlyCents: number;
  /** The whole monthly payment from that day. */
  newMonthlyCents: number;
  /** The card the payment is taken from: the last four digits. */
  method: { last4: string };
  /** The payment is being made: the Add button shows its ring and ignores a second tap. */
  submitting?: boolean;
};
