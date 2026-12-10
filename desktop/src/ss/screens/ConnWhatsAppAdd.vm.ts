/** How a step of the "Add a WhatsApp number" dialog stands. */
export type AddStepState = "done" | "current" | "todo";

/** How the verification code is sent. */
export type CodeMethod = "sms" | "call";

export type AddStep = {
  id: string;
  label: string;
  state: AddStepState;
};

/** What the person typed on the "Verify the number" step. */
export type VerifyDraft = {
  number: string;
  name: string;
  method: CodeMethod;
};

/**
 * Settings, Connections, WhatsApp Business, Add a number: the dialog's "Verify the number" step, with the four steps
 * above it. Colony's own add flow (the Meta sign in, picking the business, the number list) happens through its endpoints;
 * this screen is the step where the number and its code are asked for.
 */
export type ConnWhatsAppAddVm = {
  needsCount?: number;
  steps: AddStep[];
  number: string;
  /** The name people see on WhatsApp. */
  name: string;
  method: CodeMethod;
  /** The facts about the number that are already true (what Meta told us), each shown ticked. */
  checks: { id: string; label: string }[];
  /** Set by the page when the relay refused the number. */
  numberError?: string;
  /** Where Meta sends events for this number once it is added; shown only when it is known. */
  webhookUrl?: string;
};

/** The digits of a typed number (spaces, dashes and a leading plus are fine). */
export function digitsOf(number: string): string {
  return number.replace(/[\s()-]/g, "").replace(/^\+/, "");
}

/** A number can be sent a code when it is 8 to 15 digits (the international form) and there is a name. */
export function canSendCode(draft: VerifyDraft): boolean {
  const digits = digitsOf(draft.number);
  return (
    /^[0-9]{8,15}$/.test(digits) &&
    draft.name.trim().length > 0 &&
    draft.name.trim().length <= 100
  );
}
