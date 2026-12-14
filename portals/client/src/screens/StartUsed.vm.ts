/** The Start screen after the server said the number or the email already has a preview. */
export type StartUsedVm = {
  /**
   * The earlier preview. The server decides what to tell: `businessName` is set only for the device that made the
   * first request (ruling 6), so anyone else who types the number learns the date and nothing more.
   */
  used: {
    /** When the earlier preview was made, as shown, for example "2 December". */
    date: string;
    /** The earlier business, for example "Kasi Coals". Left out for everyone but the device that asked first. */
    businessName?: string;
  };
  /** The business name field, as typed. Starts the field; a new value replaces what was typed. */
  businessName: string;
  /** The WhatsApp number, as typed. It carries the "Already used" error. */
  phone: string;
  /** The email address, as typed. Set `emailProblem` when it does not look like an address. */
  email: string;
  emailProblem?: true;
  /** Where "It is a different business. Talk to us" goes. */
  talkHref: string;
};
