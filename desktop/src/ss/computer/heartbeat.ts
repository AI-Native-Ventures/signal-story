import { readBuildsFolder } from "./buildsFolder.ts";
import type { ComputerApi, HeartbeatBody, NativeHost } from "./types.ts";
import { ComputerApiError } from "./types.ts";

/** The relay's default cadence (`computers.heartbeat_seconds`), used until it answers with the one in force. */
export const DEFAULT_HEARTBEAT_SECONDS = 30;
/** The relay accepts 10 to 120 seconds; the answer is clamped so a bad value cannot make a tight or a stalled loop. */
const MIN_SECONDS = 10;
const MAX_SECONDS = 120;
/** After a failed call the next try waits this long, doubling to the cap, so a down relay is not hammered. */
const RETRY_FIRST_SECONDS = 5;
const RETRY_MAX_SECONDS = 60;

export type HeartbeatTimers = {
  setTimeout(fn: () => void, ms: number): unknown;
  clearTimeout(handle: unknown): void;
};

export type HeartbeatOptions = {
  api: Pick<ComputerApi, "heartbeat">;
  host: Pick<
    NativeHost,
    "appVersion" | "platform" | "homeDir" | "folderSize" | "checkAi"
  >;
  computerId: string;
  /** The builds folder as the person sees it. Read again on every beat, so the size stays current. */
  folder: () => string;
  /** Called when the relay says this device is signed out (`device_signed_out`): the loop stops and the app signs in again. */
  onSignedOut?: () => void;
  /** Called after every failed beat, with the error. */
  onError?: (error: unknown) => void;
  timers?: HeartbeatTimers;
};

export type Heartbeat = {
  /** Stops the loop. A call already in flight finishes but starts no next one. */
  stop(): void;
  /** Sends one beat now and waits for it. For the first run, which needs the first answer before it goes on. */
  beatNow(): Promise<void>;
};

const clamp = (seconds: number) =>
  Math.min(MAX_SECONDS, Math.max(MIN_SECONDS, Math.round(seconds)));

/**
 * Tells the relay this computer is on, now and then every `heartbeatSeconds` (the answer to each beat sets the next
 * wait). One beat at a time: the next is scheduled only after the last settles. A failure retries with a growing wait
 * and never stops the loop, except `device_signed_out`, which stops it for good (signing in again starts a new one).
 */
export function startHeartbeat(options: HeartbeatOptions): Heartbeat {
  const timers: HeartbeatTimers = options.timers ?? {
    setTimeout: (fn, ms) => globalThis.setTimeout(fn, ms),
    clearTimeout: (handle) =>
      globalThis.clearTimeout(handle as ReturnType<typeof setTimeout>),
  };
  let stopped = false;
  let handle: unknown;
  let retry = RETRY_FIRST_SECONDS;
  let inFlight: Promise<void> | undefined;

  const send = async (): Promise<number> => {
    const info = await readBuildsFolder(options.host, options.folder());
    const body: HeartbeatBody = {
      appVersion: options.host.appVersion,
      buildsFolder: info.folder,
      buildsFolderBytes: info.bytes,
    };
    if (options.host.checkAi) {
      try {
        body.ai = await options.host.checkAi();
      } catch {
        // The runner check failing is not a reason to miss a beat.
      }
    }
    const answer = await options.api.heartbeat(options.computerId, body);
    return clamp(answer.heartbeatSeconds);
  };

  const schedule = (seconds: number) => {
    if (stopped) return;
    handle = timers.setTimeout(() => void tick(), seconds * 1000);
  };

  const beat = (): Promise<void> => {
    if (inFlight) return inFlight;
    inFlight = (async () => {
      try {
        const next = await send();
        retry = RETRY_FIRST_SECONDS;
        schedule(next);
      } catch (error) {
        options.onError?.(error);
        if (
          error instanceof ComputerApiError &&
          error.code === "device_signed_out"
        ) {
          stopped = true;
          options.onSignedOut?.();
          return;
        }
        schedule(retry);
        retry = Math.min(RETRY_MAX_SECONDS, retry * 2);
      } finally {
        inFlight = undefined;
      }
    })();
    return inFlight;
  };

  const tick = () => beat();
  void beat();

  return {
    stop() {
      stopped = true;
      if (handle !== undefined) timers.clearTimeout(handle);
    },
    async beatNow() {
      if (handle !== undefined) timers.clearTimeout(handle);
      await beat();
    },
  };
}
