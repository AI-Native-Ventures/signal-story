/** The step the person is on. Step 1 (signed in) is always done when this screen shows. */
export type FirstRunStep = 2 | 3 | 4 | 5;

/** A connection the check could not reach. */
export type FirstRunProblem = {
  /** "WhatsApp Business". */
  name: string;
  /** What the server said, in plain words. */
  message: string;
};

/**
 * The first-run screen's view model: "Set up this computer", five steps in a card. The board draws step 2 (name the
 * computer) and, as FirstRunUnhealthy, step 4 with a connection that needs attention.
 */
export type FirstRunVm = {
  step: FirstRunStep;
  /** Who is signed in, shown under step 1: "Ada M.". */
  signedInAs: string;
  /** The name in the field (step 2), and under step 2 once it is done. */
  computerName: string;
  /** The builds folder as shown ("~/SignalStory/builds"): the default on step 3, the chosen one after it. */
  buildsFolder?: string;
  /** A call for this step is in flight: Continue shows its ring and cannot be clicked again. */
  busy?: boolean;
  /** A message the server or the computer gave for the step, shown under the field or the list. */
  error?: string;
  /** Step 4: what the connection check found. */
  connections?: {
    state: "checking" | "ok" | "problem";
    problem?: FirstRunProblem;
  };
};

/** What Continue hands to the parent. The parent does the work and answers with the next view model. */
export type FirstRunContinue =
  | { step: 2; computerName: string }
  | { step: 3 | 4 | 5 };
