/** The We're building your preview screen's view model. */
export type BuildingVm = {
  /** The business being built, for the first step's line. */
  businessName: string;
  area: string;
  /** The WhatsApp number the link will arrive on, as shown. */
  phone: string;
  /** How many posts are being made (the first week), for the second step. */
  posts: number;
  /** Where "Wrong number? Change it" goes (Start). */
  changeHref: string;
};
