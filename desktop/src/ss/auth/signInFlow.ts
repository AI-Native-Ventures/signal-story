import { t } from "@signal-story/i18n";
import { type SsApi, SsApiError } from "../api/client.ts";
import type { SignInVm } from "../screens/SignIn.vm.ts";
import { DeviceKeyError, type DeviceKeySource } from "./deviceKey.ts";

/**
 * Where a computer is in signing in. This is the whole decision, with no React and no Electron in it, so it can be
 * tested with a fake relay and a fake clock:
 *
 *   checking   asking the relay who this computer is signed in as
 *   signed-out the Sign in screen (email form, "Check your email", "This link has expired")
 *   first-run  signed in, and this computer has no computer row yet: "Set up this computer"
 *   signed-in  signed in with a computer row: the app (Home)
 *
 * A computer is signed in when the relay knows its device key and the admin is active: `GET /api/ss/me` answers 200.
 */
export type SignInStage = "checking" | "signed-out" | "first-run" | "signed-in";

export type SignInState = { stage: SignInStage; vm: SignInVm };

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
};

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
      case "unavailable":
        return t("signIn.error.offline");
      case "signing_failed":
        return t("signIn.error.keyUnavailable");
      default:
        return t("signIn.error.somethingWrong");
    }
  }
  return t("signIn.error.somethingWrong");
}

const SIGNED_OUT_CODES = new Set(["not_signed_in", "device_signed_out"]);

export function createSignInFlow(deps: SignInFlowDeps) {
  const every =
    deps.every ??
    ((callback: () => void, ms: number) => {
      const id = setInterval(callback, ms);
      return () => clearInterval(id);
    });

  let state: SignInState = { stage: "checking", vm: IDLE };
  const listeners = new Set<() => void>();
  let started = false;
  let disposed = false;
  let stopCountdown: (() => void) | null = null;
  let stopLinks: (() => void) | null = null;
  /** The sign-in being finished, so a second copy of the same link does not spend the token twice. */
  let exchanging = false;
  /** A link that arrived while the first check was still running. */
  let pendingToken: string | null = null;

  function set(next: SignInState) {
    state = next;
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

  /** The stage a signed-in computer goes to: first run when it has no computer row, otherwise the app. */
  async function enter(): Promise<void> {
    stopTimer();
    let computer: Awaited<ReturnType<SsApi["thisComputer"]>>;
    try {
      computer = await deps.api.thisComputer();
    } catch (error) {
      if (error instanceof SsApiError && SIGNED_OUT_CODES.has(error.code)) {
        set({ stage: "signed-out", vm: IDLE });
        return;
      }
      // The admin is signed in, the answer about this computer is not in. Go to first run rather than past it: a
      // computer that is not set up must not look set up.
      set({ stage: "first-run", vm: IDLE });
      return;
    }
    set({ stage: computer ? "signed-in" : "first-run", vm: IDLE });
  }

  async function check(): Promise<void> {
    try {
      await deps.api.me();
    } catch (error) {
      if (error instanceof SsApiError && SIGNED_OUT_CODES.has(error.code)) {
        set({ stage: "signed-out", vm: IDLE });
      } else {
        // The relay could not be asked. A computer that cannot prove it is signed in is signed out: the screen says
        // why, and signing in again is one email away.
        set({ stage: "signed-out", vm: { ...IDLE, error: errorText(error) } });
      }
      return;
    }
    await enter();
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
      if (
        error instanceof SsApiError &&
        (error.code === "link_used_or_expired" ||
          error.code === "bad_signature")
      ) {
        stopTimer();
        setVm({ state: "expired", email });
        return;
      }
      stopTimer();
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
    // A link is only for a computer that is signed out. Taken and dropped otherwise, so it is never kept around.
    if (state.stage === "checking") {
      pendingToken = token;
      return;
    }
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
      const token = pendingToken;
      pendingToken = null;
      if (token && state.stage === "signed-out") await spend(token);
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
      stopLinks?.();
      stopLinks = null;
      listeners.clear();
    },
  };
}

export type SignInFlow = ReturnType<typeof createSignInFlow>;
