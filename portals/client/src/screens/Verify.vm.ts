/** One of the two codes. */
export type CodeGroup = {
  /** The digits typed so far (0 to 6). Starts the boxes; a new value replaces what was typed. */
  code: string;
  /** The server accepted this code. The boxes lock and the group says Confirmed. */
  confirmed: boolean;
};

/** The Confirm it is you screen's view model: two codes, one by WhatsApp and one by email. */
export type VerifyVm = {
  /** Where the back arrow goes (Start). */
  backHref: string;
  /** Where "Change my number or email" goes (Start). */
  changeHref: string;
  /** The WhatsApp number the first code went to, as shown. */
  phone: string;
  /** The address the second code went to. */
  email: string;
  whatsapp: CodeGroup;
  emailCode: CodeGroup;
};
