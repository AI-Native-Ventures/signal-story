import { t } from "@signal-story/i18n";
import type { FirstRunContinue, FirstRunVm } from "../screens/FirstRun.vm.ts";
import {
  defaultBuildsFolder,
  displayBuildsFolder,
  MAX_FOLDER_LENGTH,
  resolveBuildsFolder,
} from "./buildsFolder.ts";
import { type Heartbeat, startHeartbeat } from "./heartbeat.ts";
import {
  type ComputerApi,
  ComputerApiError,
  type NativeHost,
} from "./types.ts";

/** What the first run hands over when its five steps are done. */
export type FirstRunDone = {
  computerId: string;
  /** The agents now run here. `false`: another computer already has them and this one stands by. */
  home: boolean;
  /** The running heartbeat. The app keeps it going for as long as it is open. */
  heartbeat: Heartbeat;
};

export type FirstRunControllerOptions = {
  api: ComputerApi;
  host: NativeHost;
  /** Who is signed in, shown under step 1. */
  signedInAs: string;
  onDone(done: FirstRunDone): void;
  /** Called when the relay reports this device signed out while the first run is going. */
  onSignedOut?: () => void;
};

type State = Omit<FirstRunVm, "signedInAs">;

/**
 * The first run's five steps as one object with no React in it: it holds the view model, does the calls each Continue
 * needs, and moves on only when they worked. The container subscribes to it; the tests drive it with fake `api` and
 * `host` and read the view model back.
 */
export function createFirstRunController(options: FirstRunControllerOptions) {
  const { api, host } = options;
  let state: State = {
    step: 2,
    computerName: host.deviceName.slice(0, 100),
    buildsFolder: defaultBuildsFolder(host.platform),
  };
  let vm: FirstRunVm = { signedInAs: options.signedInAs, ...state };
  let computerId: string | undefined;
  let heartbeat: Heartbeat | undefined;
  /** Bumped on every connection check, so an old answer arriving late is dropped. */
  let checkRun = 0;
  const listeners = new Set<() => void>();

  const set = (patch: Partial<State>) => {
    state = { ...state, ...patch };
    vm = { signedInAs: options.signedInAs, ...state };
    for (const listener of listeners) listener();
  };
  const folderNow = () =>
    state.buildsFolder ?? defaultBuildsFolder(host.platform);

  async function checkConnections() {
    const run = ++checkRun;
    set({ connections: { state: "checking" } });
    let result: Awaited<
      ReturnType<NonNullable<ComputerApi["checkConnections"]>>
    > = {};
    try {
      // Until Task 15 adds the check the call is missing and step 4 counts as passed.
      result = (await api.checkConnections?.()) ?? {};
    } catch {
      result = {
        problem: {
          name: t("firstRun.connectionsUnknown.name"),
          message: t("firstRun.connectionsUnknown.message"),
        },
      };
    }
    if (run !== checkRun) return;
    set({
      connections: result.problem
        ? { state: "problem", problem: result.problem }
        : { state: "ok" },
    });
  }

  async function step2(name: string) {
    const clean = name.trim();
    if (clean.length === 0 || clean.length > 100) return;
    try {
      const linked = await api.link({
        name: clean,
        platform: host.platform,
        appVersion: host.appVersion,
      });
      computerId = linked.id;
      set({ step: 3, computerName: clean, busy: false, error: undefined });
    } catch (error) {
      if (
        error instanceof ComputerApiError &&
        error.code === "device_signed_out"
      ) {
        options.onSignedOut?.();
      }
      set({ busy: false, error: t("firstRun.errors.link") });
    }
  }

  async function step3() {
    const id = computerId;
    if (id === undefined) return;
    const folder = folderNow();
    if (folder.length > MAX_FOLDER_LENGTH) {
      set({ busy: false, error: t("firstRun.errors.folder") });
      return;
    }
    heartbeat?.stop();
    let failed: unknown;
    const beating = startHeartbeat({
      api,
      host,
      computerId: id,
      folder: folderNow,
      onError: (error) => {
        failed = error;
      },
      onSignedOut: options.onSignedOut,
    });
    await beating.beatNow();
    // `startHeartbeat` sends its first beat itself; `beatNow` joins it. A failed first beat means the relay is not reachable.
    if (failed !== undefined) {
      beating.stop();
      set({ busy: false, error: t("firstRun.errors.heartbeat") });
      return;
    }
    heartbeat = beating;
    set({ step: 4, busy: false, error: undefined });
    void checkConnections();
  }

  async function step5() {
    const id = computerId;
    if (id === undefined || heartbeat === undefined) return;
    let home = true;
    try {
      await api.setHome(id);
    } catch (error) {
      if (
        error instanceof ComputerApiError &&
        error.code === "agents_have_a_home"
      ) {
        // Not a failure: the agents already live on another computer, so this one is the spare.
        home = false;
      } else {
        set({ busy: false, error: t("firstRun.errors.agents") });
        return;
      }
    }
    set({ busy: false, error: undefined });
    options.onDone({ computerId: id, home, heartbeat });
  }

  return {
    getViewModel: () => vm,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    /** Continue on the current step. Ignored while a call is in flight or the step's own condition is not met. */
    async onContinue(next: FirstRunContinue) {
      if (state.busy || next.step !== state.step) return;
      if (next.step === 4 && state.connections?.state !== "ok") return;
      set({ busy: true, error: undefined });
      if (next.step === 2) await step2(next.computerName);
      else if (next.step === 3) await step3();
      else if (next.step === 4) set({ step: 5, busy: false });
      else await step5();
    },
    /** "Choose folder": opens the native picker (a stub in e2e). Cancelling leaves the folder as it was. */
    async onChooseFolder() {
      if (state.step !== 3 || state.busy) return;
      const start = resolveBuildsFolder(
        folderNow(),
        host.platform,
        host.homeDir,
      );
      const chosen = await host.chooseFolder(start);
      if (chosen === null) return;
      if (chosen.length > MAX_FOLDER_LENGTH) {
        set({ error: t("firstRun.errors.folder") });
        return;
      }
      set({
        buildsFolder: displayBuildsFolder(chosen, host.platform, host.homeDir),
        error: undefined,
      });
    },
    onCheckAgain() {
      if (state.step !== 4) return;
      void checkConnections();
    },
    /** Stops what the first run started, unless it was handed over by `onDone`. */
    dispose(handedOver = false) {
      checkRun += 1;
      if (!handedOver) heartbeat?.stop();
    },
  };
}
