/**
 * The code step both entry flows share: "Enter your code", six boxes, Continue and "Send it again". The apply flow
 * (board entrepreneur/Code, ConfirmNumber.tsx) and the sign-in flow (board entrepreneur/SignCode, SignCode.tsx) draw the
 * same page with a different back arrow, so the view model, the screen and the rules live here once.
 *
 * Every change is a new view model made by a function below, so the screen holds no copy of it and a late answer can
 * never leave an old code or an old countdown on the page.
 */

/** The code is six digits (the server's code_shape_ok). */
export const CODE_LENGTH = 6;
/** The server's gap between two codes for one number (30 second resend gap). */
export const RESEND_GAP_SECONDS = 30;

/**
 * Why the last try failed, as a word the screen turns into a sentence. wrong_code is the boxes' own error state; the
 * others are a band above. null: nothing failed.
 */
export type CodeProblem = "wrong_code" | "too_many" | "network" | null;

export type CodeStepVm = {
  /** Where the back arrow goes. */
  backHref: string;
  /** The number the code went to, as the person typed it, for example "073 555 0118". */
  cell: string;
  /** The digits typed so far (0 to 6 of them). */
  code: string;
  /** The code is being checked: Continue shows the loading look. */
  checking: boolean;
  problem: CodeProblem;
  /** Seconds until "Send it again" works. 0: it works now. */
  resendIn: number;
};

/** What a failed call tells us: its HTTP status, the server's error word and, on a 429, how long to wait. */
export type CallFailure = {
  status: number;
  code?: string;
  retryAfterSeconds?: number;
};

/** A fresh page for a number a code has just gone to: nothing typed, "Send it again" waits the server's gap. */
export function freshCodeStep(backHref: string, cell: string): CodeStepVm {
  return {
    backHref,
    cell,
    code: "",
    checking: false,
    problem: null,
    resendIn: RESEND_GAP_SECONDS,
  };
}

/** The boxes changed. Only digits count and only the first six; a new edit clears the last failure. */
export function typeCode(vm: CodeStepVm, raw: string): CodeStepVm {
  return {
    ...vm,
    code: raw.replace(/\D/g, "").slice(0, CODE_LENGTH),
    problem: null,
  };
}

/** Continue works with all six digits and nothing being checked. */
export function canContinue(vm: CodeStepVm): boolean {
  return vm.code.length === CODE_LENGTH && !vm.checking;
}

/** Continue was tapped and the code left: the loading look. */
export function checkStarted(vm: CodeStepVm): CodeStepVm {
  return { ...vm, checking: true, problem: null };
}

/**
 * The code was refused. 401 wrong_code is the error state and clears the boxes; 429 is "too many tries" (the code is
 * dead, the person asks for a new one); anything else, a lost connection included, is "network" and keeps the digits so
 * the person can tap Continue again.
 */
export function checkFailed(vm: CodeStepVm, failure: CallFailure): CodeStepVm {
  if (failure.status === 401 && failure.code === "wrong_code")
    return { ...vm, checking: false, problem: "wrong_code", code: "" };
  if (failure.status === 429)
    return { ...vm, checking: false, problem: "too_many", code: "" };
  return { ...vm, checking: false, problem: "network" };
}

/** "Send it again" was answered (202): a new code is on its way, the boxes start empty and the wait starts again. */
export function resendDone(
  vm: CodeStepVm,
  answer?: { retryAfterSeconds?: number },
): CodeStepVm {
  return {
    ...vm,
    code: "",
    problem: null,
    resendIn: Math.max(
      0,
      Math.ceil(answer?.retryAfterSeconds ?? RESEND_GAP_SECONDS),
    ),
  };
}

/**
 * "Send it again" was refused. 429 carries retryAfterSeconds (the server's 30 second gap, or the rest of an hour when five
 * codes were sent): that wait is shown as the countdown. Without a number the 30 second gap is used. Any other failure
 * is "network" and the button stays ready.
 */
export function resendFailed(vm: CodeStepVm, failure: CallFailure): CodeStepVm {
  if (failure.status === 429) {
    return {
      ...vm,
      // A fresh wait replaces the last failure's sentence: the countdown is the news now.
      problem: null,
      resendIn: Math.max(
        0,
        Math.ceil(failure.retryAfterSeconds ?? RESEND_GAP_SECONDS),
      ),
    };
  }
  return { ...vm, problem: "network" };
}

/** One second went by. */
export function tick(vm: CodeStepVm): CodeStepVm {
  return vm.resendIn > 0 ? { ...vm, resendIn: vm.resendIn - 1 } : vm;
}
