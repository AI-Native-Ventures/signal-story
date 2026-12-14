import { t } from "@signal-story/i18n";
import { type SsApi, SsApiError } from "../api/client.ts";
import type { SignInVm } from "../screens/SignIn.vm.ts";
import { DeviceKeyError, type DeviceKeySource } from "./deviceKey.ts";

/**
 * Where a computer is in signing in. This is the whole decision, with no React and no Electron in it, so it can be
 * tested with a fake relay and a fake clock:
 *
 *   checking    asking the relay who this computer is signed in as
 *   signed-out  the Sign in screen (email form, "Check your email", "This link has expired")
 *   first-run   signed in, and this computer has no computer row yet: "Set up this computer"
 *   signed-in   signed in with a computer row: the app (Home)
 *   unreachable the relay could not be asked (network, timeout, a server error): a page with "Try again" that also
 *               retries by itself a few times with a growing wait, then stops and says so
 *
 * A computer is signed in when the relay knows its device key and the admin is active: `GET /api/ss/me` answers 200.
 * The decision only moves on a DEFINITE answer: Sign in on a 401 with a signed-out code, first run on a 404 for the
 * computer row. Anything else is "could not find out", never "signed out" and never "not set up": a signed-in admin
 * who opens the app during a network blip must not be stranded on a page with no way back (repo rule 6).
 */
export type SignInStage =
  | "checking"
  | "signed-out"
  | "first-run"
  | "signed-in"
  | "unreachable";

/** What the unreachable page shows: why, and whether the app is still retrying by itself. */
export type UnreachableInfo = {
  problem: "offline" | "server" | "other";
  phase: "waiting" | "trying" | "stopped";
};

export type SignInState = {
  stage: SignInStage;
  vm: SignInVm;
  retry?: UnreachableInfo;
};

export type SignInFlowDeps = {
  api: Pick<SsApi, "requestLink" | "exchange" | "me" | "thisComputer">;
  deviceKey: Pick<DeviceKeySource, "get" | "signAuthToken">;
  /** The name this computer shows in the admin's device list. */
  computerName: () => Promise<string>;
  platform: () => "macos" | "windows";
  /** The one-time link the OS handed the app, if one is waiting (and forgets it). */
  takeLink: () => Promise<string | null>;
  /** Told when a new link arrives while the app is open. Returns the way to stop listening. */
  onLink: (callback: () => void) => () => void;
  /** `setInterval`, replaceable in tests. Returns the way to stop it. */
  every?: (callback: () => void, ms: number) => () => void;
  /** `setTimeout`, replaceable in tests. Returns the way to cancel it. */
  after?: (callback: () => void, ms: number) => () => void;
};

/**
 * The waits between automatic retries while the relay cannot be reached: four tries, then a stop with a "Try again"
 * button (which starts a fresh run of four). Bounded on purpose, so a relay that stays down is not hammered.
 */
export const RETRY_WAITS_MS = [2_000, 5_000, 15_000, 30_000];

const TOKEN_SHAPE = /^[A-Za-z0-9_-]{43}$/;
const EMAIL_SHAPE = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;
/** Sign-in mail takes at least this long to ask for again; the relay's own gap is the same 30 seconds. */
const FALLBACK_RESEND_SECONDS = 30;

const IDLE: SignInVm = { state: "idle", email: "" };

/** The words for a failure, from the relay's machine code. Never the relay's own text, never a token or an address. */
export function errorText(error: unknown): string {
  if (error instanceof DeviceKeyError) {
    return error.reason === "unavailable"
      ? t("signIn.error.offline")
      : t("signIn.error.keyUnavailable");
  }
  if (error instanceof SsApiError) {
    switch (error.code) {
      case "too_soon":
        return t("signIn.error.tooSoon");
      case "too_many_links":
        return t("signIn.error.tooManyLinks");
      case "slow_down":
        return t("signIn.error.slowDown");
      case "device_in_use":
        return t("signIn.error.deviceInUse");
      case "network_error":
      case "timeout":
        return t("signIn.error.offline");
      case "unavailable":
        return t("signIn.error.serverTrouble");
      case "signing_failed":
        return t("signIn.error.keyUnavailable");
      default:
        return t("signIn.error.somethingWrong");
    }
  }
  return t("signIn.error.somethingWrong");
}

const SIGNED_OUT_CODES = new Set(["not_signed_in", "device_signed_out"]);

/** A definite "this computer is signed out": the relay answered 401 with one of its signed-out codes. */
function isSignedOut(error: unknown): boolean {
  return (
    error instanceof SsApiError &&
    error.status === 401 &&
    SIGNED_OUT_CODES.has(error.code)
  );
}

/** Why the relay could not be asked, for the unreachable page. Only offline and server trouble are retried. */
export function problemOf(error: unknown): UnreachableInfo["problem"] {
  if (error instanceof SsApiError) {
    if (error.code === "network_error" || error.code === "timeout")
      return "offline";
    if (error.code === "unavailable" || (error.status ?? 0) >= 500)
      return "server";
  }
  return "other";
}

export function createSignInFlow(deps: SignInFlowDeps) {
  const every =
    deps.every ??
    ((callback: () => void, ms: number) => {
      const id = setInterval(callback, ms);
      return () => clearInterval(id);
    });
  const after =
    deps.after ??
    ((callback: () => void, ms: number) => {
      const id = setTimeout(callback, ms);
      return () => clearTimeout(id);
    });

  let state: SignInState = { stage: "checking", vm: IDLE };
  const listeners = new Set<() => void>();
  let started = false;
  let disposed = false;
  let stopCountdown: (() => void) | null = null;
  let stopLinks: (() => void) | null = null;
  /** The sign-in being finished, so a second copy of the same link does not spend the token twice. */
  let exchanging = false;
  /** A link that arrived while the app could not yet act on it (first check running, or the relay unreachable). */
  let pendingToken: string | null = null;
  /** What "Try again" runs while the stage is `unreachable`, and how many automatic tries this run has used. */
  let resume: (() => Promise<void>) | null = null;
  let autoTries = 0;
  /**
   * True while a held link is being spent again by `resumeExchange`. The screen passes through "signed out" for that
   * (it shows the form working), which would otherwise reset the retry count and make the wait start over forever.
   */
  let keepBudget = false;
  let cancelWait: (() => void) | null = null;
  let resuming = false;

  function stopWait() {
    cancelWait?.();
    cancelWait = null;
  }

  function set(next: SignInState) {
    state = next;
    if (next.stage !== "unreachable") {
      // Out of the unreachable stage: nothing is left to retry, and the next failure starts a fresh run.
      stopWait();
      if (!keepBudget) {
        resume = null;
        autoTries = 0;
      }
    }
    for (const listener of listeners) listener();
  }

  function setVm(vm: SignInVm) {
    set({ stage: state.stage, vm });
  }

  function stopTimer() {
    stopCountdown?.();
    stopCountdown = null;
  }

  function startCountdown(seconds: number) {
    stopTimer();
    let left = seconds;
    stopCountdown = every(() => {
      left -= 1;
      if (state.vm.state !== "sent") {
        stopTimer();
        return;
      }
      if (left <= 0) {
        stopTimer();
        setVm({ ...state.vm, resendInSeconds: undefined });
        return;
      }
      setVm({ ...state.vm, resendInSeconds: left });
    }, 1000);
  }

  function sent(email: string, seconds: number) {
    const left = Math.max(0, Math.floor(seconds));
    setVm({
      state: "sent",
      email,
      resendInSeconds: left > 0 ? left : undefined,
    });
    if (left > 0) startCountdown(left);
    else stopTimer();
  }

  /**
   * The relay could not be asked, so nothing is known about this computer. Show the unreachable page and run `again`
   * by itself after a growing wait, up to four times; then stop and leave "Try again" to the person. Offline and
   * server trouble are retried; any other failure stops at once (retrying will not change it).
   */
  function unreachable(error: unknown, again: () => Promise<void>) {
    stopTimer();
    stopWait();
    resume = again;
    const problem = problemOf(error);
    if (problem === "other" || autoTries >= RETRY_WAITS_MS.length) {
      set({
        stage: "unreachable",
        vm: IDLE,
        retry: { problem, phase: "stopped" },
      });
      return;
    }
    const wait = RETRY_WAITS_MS[autoTries] ?? RETRY_WAITS_MS.at(-1) ?? 30_000;
    autoTries += 1;
    set({
      stage: "unreachable",
      vm: IDLE,
      retry: { problem, phase: "waiting" },
    });
    cancelWait = after(() => {
      cancelWait = null;
      void runResume();
    }, wait);
  }

  async function runResume(): Promise<void> {
    const again = resume;
    if (!again || disposed || resuming) return;
    resuming = true;
    stopWait();
    const problem = state.retry?.problem ?? "offline";
    set({
      stage: "unreachable",
      vm: IDLE,
      retry: { problem, phase: "trying" },
    });
    try {
      await again();
    } finally {
      resuming = false;
    }
  }

  /** The Sign in screen. A link that was waiting is spent now. */
  async function toSignedOut(): Promise<void> {
    set({ stage: "signed-out", vm: IDLE });
    const token = pendingToken;
    pendingToken = null;
    if (token) await spend(token);
  }

  /** The stage a signed-in computer goes to: first run when it has no computer row, otherwise the app. */
  async function enter(): Promise<void> {
    stopTimer();
    let computer: Awaited<ReturnType<SsApi["thisComputer"]>>;
    try {
      computer = await deps.api.thisComputer();
    } catch (error) {
      if (isSignedOut(error)) {
        await toSignedOut();
        return;
      }
      // First run only on a definite "no computer row" (the client turns a 404 into null). A failure to find out is
      // not that: this computer may well be set up.
      unreachable(error, enter);
      return;
    }
    pendingToken = null;
    set({ stage: computer ? "signed-in" : "first-run", vm: IDLE });
  }

  async function check(): Promise<void> {
    try {
      await deps.api.me();
    } catch (error) {
      if (isSignedOut(error)) {
        await toSignedOut();
      } else {
        unreachable(error, check);
      }
      return;
    }
    await enter();
  }

  /**
   * Finish a sign-in that was held across a network failure. The first try may have gone through with only the answer
   * lost, so ask the relay who this computer is before spending the token a second time.
   */
  async function resumeExchange(token: string, email: string): Promise<void> {
    try {
      await deps.api.me();
      await enter();
      return;
    } catch (error) {
      if (!isSignedOut(error)) {
        unreachable(error, () => resumeExchange(token, email));
        return;
      }
    }
    // A newer link that arrived meanwhile is the one that works.
    const use = pendingToken ?? token;
    pendingToken = null;
    // One retry budget across the whole resume: it is spent by the failures, and reset only when the sign-in ends
    // (signed in, an expired link, an error that is not a network one) or the person presses Try again.
    keepBudget = true;
    try {
      set({ stage: "signed-out", vm: { state: "sending", email } });
      await spend(use);
    } finally {
      keepBudget = false;
    }
    if (state.stage !== "unreachable") {
      resume = null;
      autoTries = 0;
    }
  }

  async function spend(token: string): Promise<void> {
    if (exchanging) return;
    exchanging = true;
    const email = state.vm.email;
    const wasForm = state.vm.state !== "sent";
    if (wasForm) setVm({ state: "sending", email });
    try {
      const device = await deps.deviceKey.get();
      const [signature, deviceName] = await Promise.all([
        deps.deviceKey.signAuthToken(token),
        deps.computerName(),
      ]);
      await deps.api.exchange({
        token,
        devicePubkey: device.publicKey,
        deviceName,
        platform: deps.platform(),
        signature,
      });
    } catch (error) {
      exchanging = false;
      stopTimer();
      if (
        error instanceof SsApiError &&
        error.code === "link_used_or_expired"
      ) {
        setVm({ state: "expired", email });
        return;
      }
      // A relay that could not be reached did not spend the token: keep it, so "Try again" can finish the sign-in.
      if (error instanceof SsApiError && problemOf(error) !== "other") {
        unreachable(error, () => resumeExchange(token, email));
        return;
      }
      // Anything else (a bad signature, a device key problem) is not an expired link and says what it is.
      setVm({ state: "idle", email, error: errorText(error) });
      return;
    }
    exchanging = false;
    await enter();
  }

  async function collectLink(): Promise<void> {
    if (disposed) return;
    let token: string | null;
    try {
      token = await deps.takeLink();
    } catch {
      return;
    }
    if (!token || !TOKEN_SHAPE.test(token)) return;
    // Held while the answer about this computer is not in (the first check, or the relay unreachable): it is spent
    // if the computer turns out to be signed out, dropped if it is signed in.
    if (state.stage === "checking" || state.stage === "unreachable") {
      pendingToken = token;
      return;
    }
    // A link is only for a computer that is signed out. Taken and dropped otherwise, so it is never kept around.
    if (state.stage !== "signed-out") return;
    await spend(token);
  }

  return {
    getState: () => state,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },

    /** Check who this computer is, pick up a link the app was opened with, and listen for the next one. */
    async start(): Promise<void> {
      if (started) return;
      started = true;
      stopLinks = deps.onLink(() => void collectLink());
      await collectLink();
      await check();
    },

    /**
     * Ask the relay who this computer is, from the start: signed out goes to Sign in, a computer row goes to the app. The
     * first run calls it once it has made the computer row (or the relay says this device was signed out meanwhile).
     */
    async recheck(): Promise<void> {
      await check();
    },

    /** "Try again" on the unreachable page: asks again now, and starts a fresh run of automatic tries. */
    async tryAgain(): Promise<void> {
      if (state.stage !== "unreachable" || resuming) return;
      autoTries = 0;
      await runResume();
    },

    /** The email card was submitted. */
    async submit(raw: string): Promise<void> {
      if (state.stage !== "signed-out" || state.vm.state === "sending") return;
      const email = raw.trim();
      if (!EMAIL_SHAPE.test(email)) {
        setVm({
          state: "idle",
          email,
          error: t("signIn.error.invalidEmail"),
        });
        return;
      }
      setVm({ state: "sending", email });
      try {
        const { retryAfterSeconds } = await deps.api.requestLink(email);
        sent(email, retryAfterSeconds || FALLBACK_RESEND_SECONDS);
      } catch (error) {
        setVm({ state: "idle", email, error: errorText(error) });
      }
    },

    /** "Send again" on the sent card. The relay holds one link per address per 30 seconds, so this waits for the count. */
    async resend(): Promise<void> {
      const { vm } = state;
      if (state.stage !== "signed-out" || vm.state !== "sent") return;
      if (vm.resendInSeconds !== undefined) return;
      try {
        const { retryAfterSeconds } = await deps.api.requestLink(vm.email);
        sent(vm.email, retryAfterSeconds || FALLBACK_RESEND_SECONDS);
      } catch (error) {
        stopTimer();
        setVm({ state: "idle", email: vm.email, error: errorText(error) });
      }
    },

    /** "Use a different email": back to an empty form. */
    differentEmail(): void {
      if (state.stage !== "signed-out") return;
      stopTimer();
      setVm(IDLE);
    },

    /** "Send a new link" on the expired card: back to the form with the address kept. */
    newLink(): void {
      if (state.stage !== "signed-out") return;
      stopTimer();
      setVm({ state: "idle", email: state.vm.email });
    },

    dispose(): void {
      disposed = true;
      stopTimer();
      stopWait();
      // A link held for a later try is a one-time secret: do not keep it, or the step that would spend it.
      pendingToken = null;
      resume = null;
      stopLinks?.();
      stopLinks = null;
      listeners.clear();
    },
  };
}

export type SignInFlow = ReturnType<typeof createSignInFlow>;
