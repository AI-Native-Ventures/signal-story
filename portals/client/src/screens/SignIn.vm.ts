/** The Sign in screen's view model: the number the owner types, and what is wrong with it, if anything. */
export type SignInVm = {
  /** The WhatsApp number as typed, for example "082 555 0142". Starts the field; a new value replaces what was typed. */
  phone: string;
  /** Set when the server did not accept the number. The field shows its error state and the screen's own words. */
  problem?: "phone";
};
