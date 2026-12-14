import type { CodeStepVm } from "./CodeStep.vm.ts";

/**
 * "Confirm the number" (board entrepreneur/Code), the third page of the apply flow: the code that went to the WhatsApp
 * number from "About you". The rules (six digits enable Continue, the 30 second wait on "Send it again", a wrong code)
 * are CodeStep.vm.ts, shared with the sign-in code page.
 */
export type ConfirmNumberVm = CodeStepVm;
