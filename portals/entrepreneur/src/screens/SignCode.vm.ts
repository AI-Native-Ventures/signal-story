import type { CodeStepVm } from "./CodeStep.vm.ts";

/**
 * "Enter your code" at sign in (board entrepreneur/SignCode): the code that went to the WhatsApp number from "Sign in".
 * The rules (six digits enable Continue, a 429 shows the server's wait on "Send it again", a 401 wrong_code is the error
 * state and clears the boxes) are CodeStep.vm.ts, shared with the apply flow's code page.
 */
export type SignCodeVm = CodeStepVm;
