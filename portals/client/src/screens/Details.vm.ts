/** The details of a business the owner can ask to change, in the order they are shown. */
export type DetailTopic =
  | "name"
  | "hours"
  | "address"
  | "phone"
  | "menu"
  | "about";

/** The My business details screen's view model. Every value is shown as the owner would read it. */
export type DetailsVm = {
  /** The business, the grey name in the top bar. */
  businessName: string;
  name: string;
  hours: string;
  address: string;
  /** Phone and WhatsApp, as written on the website. */
  phone: string;
  /** How many items the menu holds. Absent for a business with no menu: the row is not drawn. */
  menuItems?: number;
  about: string;
};
