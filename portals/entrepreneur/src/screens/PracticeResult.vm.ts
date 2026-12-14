import { t } from "@signal-story/i18n";

/**
 * The practice call result's view model (GET /api/ss/team/practice/{id} once the call is done): the four checks the server
 * ticked (each only with a quote from the transcript), whether she passed (3 of 4), and how long the call was.
 * `practiceResultVm` builds it.
 */
export const PRACTICE_CHECKS = [
  "said_who",
  "said_why",
  "sent_link",
  "asked_next_step",
] as const;
export type PracticeCheckId = (typeof PRACTICE_CHECKS)[number];

export type PracticeCheckVm = { id: PracticeCheckId; ticked: boolean };

export type PracticeResultVm = {
  /** The person's name as shown in the top bar. */
  name: string;
  /** She passed: 3 of the 4 checks. */
  passed: boolean;
  /** How long the call was, as "2 minutes 40", for the line under the title. */
  duration: string;
  /** Who the agent played, for example "salon owner". */
  owner: string;
  /** The four checks, in order. An unticked one also shows a line to try next time. */
  checks: PracticeCheckVm[];
  /**
   * This browser can listen (SpeechRecognition). When it cannot, the button that starts a call again is disabled and
   * says "Use Chrome or Safari".
   */
  supported: boolean;
  /** "Start my 5 trial calls": the calls list. */
  trialHref: string;
  /** "Do the practice call again". */
  againHref: string;
  /** The back arrow: the training list. */
  backHref: string;
};

/** The call as the server sends it when it is done. `checks` maps a check id to whether it was ticked. */
export type PracticeResultResponse = {
  passed: boolean;
  seconds: number;
  owner: string;
  checks: Partial<Record<string, boolean>>;
};

/** "2 minutes 40", "1 minute", "45 seconds": the length of the call as the line under the title reads it. */
export function callDuration(totalSeconds: number): string {
  const whole = Math.max(0, Math.floor(totalSeconds));
  const minutes = Math.floor(whole / 60);
  const seconds = whole % 60;
  if (minutes === 0)
    return t("entrepreneur.practice-result.durationSeconds", { seconds });
  if (seconds === 0) {
    return minutes === 1
      ? t("entrepreneur.practice-result.durationOneMinute")
      : t("entrepreneur.practice-result.durationMinutes", { minutes });
  }
  return minutes === 1
    ? t("entrepreneur.practice-result.durationOneMinuteSeconds", { seconds })
    : t("entrepreneur.practice-result.durationMinutesSeconds", {
        minutes,
        seconds,
      });
}

export function practiceResultVm(
  name: string,
  response: PracticeResultResponse,
  options: { supported?: boolean } = {},
): PracticeResultVm {
  return {
    name,
    passed: response.passed,
    duration: callDuration(response.seconds),
    owner: response.owner,
    checks: PRACTICE_CHECKS.map((id) => ({
      id,
      ticked: response.checks[id] === true,
    })),
    supported: options.supported ?? true,
    trialHref: "/calls",
    againHref: "/training/practice",
    backHref: "/training",
  };
}
