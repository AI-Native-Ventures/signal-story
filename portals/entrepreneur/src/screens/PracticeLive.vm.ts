/**
 * The live practice call's view model (GET /api/ss/team/practice/{id}, asked again every 1500 ms while the call runs): who
 * the agent is playing, how long the call has run, and the owner's last line and a hint to help her along.
 */
export type PracticeLiveVm = {
  /** The person's name as shown in the top bar. */
  name: string;
  /** Who the agent plays, for example "Sis Thandi, salon owner". */
  owner: string;
  /** How long the call has run, in seconds, when this view model was made. */
  seconds: number;
  /**
   * When the call started (epoch milliseconds). With a clock the timer counts on from here every second; without one
   * (the harness, a still picture) the timer shows `seconds`.
   */
  startedAt: number | null;
  /** The owner's last line, under "She just said". Null until she has said something. */
  ownerLine: string | null;
  /** A hint for what to say next. Shown when "Hint" is pressed. Null when there is none yet. */
  hint: string | null;
  /** Where "End" goes once the call is ended: the result page of this call. */
  endHref: string;
};

/** The clock the screen reads. The real one by default; a test hands over a fake it can move by hand. */
export type Clock = {
  /** Milliseconds since the epoch. */
  now(): number;
  setInterval(run: () => void, ms: number): unknown;
  clearInterval(handle: unknown): void;
};

export const realClock: Clock = {
  now: () => Date.now(),
  setInterval: (run, ms) => globalThis.setInterval(run, ms),
  clearInterval: (handle) =>
    globalThis.clearInterval(handle as ReturnType<typeof setInterval>),
};

/** How often the app asks for the owner's line and the hint while the call runs. */
export const POLL_MS = 1500;

/** "1:12" for 72 seconds, "0:05" for 5, "12:00" for 720. */
export function callTimer(totalSeconds: number): string {
  const whole = Math.max(0, Math.floor(totalSeconds));
  const minutes = Math.floor(whole / 60);
  const seconds = whole % 60;
  return `${minutes}:${String(seconds).padStart(2, "0")}`;
}

/** The seconds on the timer: counted from `startedAt` when there is a clock and a start, else the view model's own. */
export function elapsedSeconds(
  vm: Pick<PracticeLiveVm, "seconds" | "startedAt">,
  nowMs: number | null,
): number {
  if (nowMs === null || vm.startedAt === null) return vm.seconds;
  return Math.max(0, Math.floor((nowMs - vm.startedAt) / 1000));
}
