/** A client's own logo as it is set: the wordmark and the line under it, on the client's own colour. */
export type BrandLogo = {
  /** The wordmark, for example "KASI COALS". */
  name: string;
  /** The line under it, for example "SHISA NYAMA". */
  tagline: string;
  /** The client's own colours: any CSS colour. Client data, not interface colours. */
  background: string;
  color: string;
};

export type BrandColour = {
  /** The colour's name, for example "Charcoal". */
  name: string;
  /** Any CSS colour. */
  color: string;
};

/** The My brand screen's view model. */
export type BrandVm = {
  /** The business, the grey name in the top bar. */
  businessName: string;
  logo: BrandLogo;
  colours: readonly BrandColour[];
  /**
   * The monthly price of the plan that includes a full rebrand, in cents (R1,500). Absent on that plan: the upsell card is
   * not drawn at all.
   */
  upgradeMonthlyCents?: number;
};
