/** The Buy my website screen's view model. Amounts are whole cents; dates arrive written out (Africa/Johannesburg). */
export type BuyVm = {
  /** The business, the grey name in the top bar. */
  businessName: string;
  /** The once-off price in cents (R5,000). */
  priceCents: number;
  /** The day the monthly payments stop, for example "25 December". */
  monthlyStopsLabel: string;
  /** The day posts and changes stop, for example "25 December". */
  postsStopLabel: string;
  /** The payment is being made: the button shows its ring and ignores a second tap. */
  submitting?: boolean;
};
