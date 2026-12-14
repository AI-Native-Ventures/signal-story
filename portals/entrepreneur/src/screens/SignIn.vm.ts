/**
 * "Sign in" (board entrepreneur/SignIn): the WhatsApp number, and a code sent to it. The view model is the whole page, so
 * the screen holds no copy of it: every change is a new view model made by the functions below.
 */

/** The fewest digits a number can have to be worth asking the server about: 82 555 0190 without the leading zero. */
export const MIN_DIGITS = 9;

/** Why the last try failed, as a word the screen turns into a sentence. null: nothing failed. */
export type SignInProblem = "too_many" | "network" | null;

export type SignInVm = {
  /** The number as typed. The server reads any South African way of writing it. */
  cell: string;
  /** The request is on its way: "Send my code" shows the loading look and ignores taps. */
  sending: boolean;
  problem: SignInProblem;
};

/** A new page, nothing typed. */
export function emptySignIn(): SignInVm {
  return { cell: "", sending: false, problem: null };
}

/** The number changed. A new edit clears the last failure. */
export function typeCell(vm: SignInVm, cell: string): SignInVm {
  return { ...vm, cell, problem: null };
}

/** How many digits the person has typed. */
export function digitCount(cell: string): number {
  return cell.replace(/\D/g, "").length;
}

/** "Send my code" works from 9 digits on, while nothing is being sent. */
export function canSendCode(vm: SignInVm): boolean {
  return digitCount(vm.cell) >= MIN_DIGITS && !vm.sending;
}

/** The number the code page shows and the request carries: what was typed, without the spaces at the ends. */
export function numberTyped(vm: SignInVm): string {
  return vm.cell.trim();
}

/** "Send my code" was tapped and the request left: the loading look. */
export function sendStarted(vm: SignInVm): SignInVm {
  return { ...vm, sending: true, problem: null };
}

/**
 * The request failed. The server answers 202 for every number it is asked about (it never says who works here), so a
 * failure is a 429 (too many codes for this number, or from this phone) or a connection that did not get through. The number
 * stays as typed.
 */
export function sendFailed(
  vm: SignInVm,
  failure: { status: number },
): SignInVm {
  return {
    ...vm,
    sending: false,
    problem: failure.status === 429 ? "too_many" : "network",
  };
}
