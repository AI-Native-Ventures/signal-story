/** What the owner types on the Start screen. Every value is plain text as typed. */
export type StartFields = {
  businessName: string;
  /** What kind of business, in the owner's words, for example "Shisa nyama". */
  kind: string;
  area: string;
  /** The WhatsApp number, for example "082 555 0142". */
  phone: string;
  email: string;
  /** A Facebook page or Google link. Optional: an empty string means none. */
  link: string;
};

/** The Start from the website screen's view model. */
export type StartVm = {
  /** Starts the fields. A new value (a different object content) replaces what was typed. */
  fields: StartFields;
  /** Set when the server did not accept one of the two contacts: the field shows its error state. */
  problem?: {
    phone?: true;
    email?: true;
  };
};
