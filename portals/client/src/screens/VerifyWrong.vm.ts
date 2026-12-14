import type { VerifyVm } from "./Verify.vm.ts";

/** The Confirm it is you screen after one code was refused. */
export type VerifyWrongVm = VerifyVm & {
  /** Which code was refused. Its boxes turn red and carry the message. */
  wrong: "whatsapp" | "email";
  /**
   * How many tries are left on that code: 2 and 1 say so; 0 means the code is burned and a new one is needed
   * (the message then says so, and "Send a new ... code" is the way on).
   */
  triesLeft: 0 | 1 | 2;
};
