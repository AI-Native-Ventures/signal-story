/**
 * The Agreement screen's view model (GET /api/ss/team/agreement): the agreement in plain lines, which the person reads
 * and then signs with a WhatsApp code. The lines come from the server (the lawyer's text is a later content change, not
 * a code change), so the screen never writes one of them itself.
 */
export type AgreementVm = {
  /** The person's name as shown in the top bar, for example "Nandi P.". */
  name: string;
  /** The agreement in plain lines, in order. The server sends seven. */
  lines: string[];
  /** "I have read this and I agree" is ticked. "Sign with a WhatsApp code" waits for it. */
  agreed: boolean;
  /** Where "Read the full agreement" goes (the lawyer's full text). */
  fullHref: string;
};
