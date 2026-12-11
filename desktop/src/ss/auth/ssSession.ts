import { useEffect, useSyncExternalStore } from "react";
import { invokeTauri } from "@/shared/api/tauriTransport";
import { createSsApi } from "../api/client.ts";
import { deviceKey } from "./deviceKey.ts";
import {
  type SignInFlow,
  type SignInState,
  createSignInFlow,
} from "./signInFlow.ts";

/**
 * The Electron main window's Signal Story bridge (`electron/preload.cjs`). Absent in a plain browser, in the mock-bridge
 * test builds and in every window but the main one; there the app is not gated by Signal Story sign-in.
 */
export type SignalStoryBridge = {
  /** The newest sign-in link's token, once (null when none is waiting). */
  takeLink: () => Promise<string | null>;
  config: () => Promise<{ apiBase: string | null; packaged: boolean }>;
  /** Called when a link arrives. Returns the way to stop listening. */
  onLink: (callback: () => void) => () => void;
};

declare global {
  interface Window {
    colonySignalStory?: SignalStoryBridge;
  }
}

/** Whether this window signs in to Signal Story: the Electron main window, which has the bridge. */
export function signalStorySignInEnabled(): boolean {
  return (
    typeof window !== "undefined" && window.colonySignalStory !== undefined
  );
}

/**
 * Where the relay is: `SS_API_BASE` when one was set for this run (the fixture server, a local relay), otherwise the
 * relay this build is made for.
 */
export async function ssApiBase(): Promise<string> {
  const config = await window.colonySignalStory?.config();
  if (config?.apiBase) return config.apiBase;
  return invokeTauri<string>("get_relay_http_url");
}

async function signRelayEvent(input: {
  kind: number;
  content: string;
  tags: string[][];
}): Promise<unknown> {
  const eventJson = await invokeTauri<string>("sign_event", input);
  return JSON.parse(eventJson);
}

function platform(): "macos" | "windows" {
  const reported = window.colonyDesktop?.platform ?? navigator.platform ?? "";
  return /^win/i.test(reported) ? "windows" : "macos";
}

/** The app's one API client and one sign-in flow: every screen reads the same state. */
export const ssApi = createSsApi({ baseUrl: ssApiBase, sign: signRelayEvent });

let flow: SignInFlow | null = null;

export function getSignInFlow(): SignInFlow {
  flow ??= createSignInFlow({
    api: ssApi,
    deviceKey,
    computerName: () => invokeTauri<string>("ss_device_name"),
    platform,
    takeLink: async () => (await window.colonySignalStory?.takeLink()) ?? null,
    onLink: (callback) =>
      window.colonySignalStory?.onLink(callback) ?? (() => {}),
  });
  return flow;
}

/** The sign-in state, starting the check the first time anything asks. */
export function useSignInState(): { state: SignInState; flow: SignInFlow } {
  const current = getSignInFlow();
  useEffect(() => {
    void current.start();
  }, [current]);
  const state = useSyncExternalStore(current.subscribe, current.getState);
  return { state, flow: current };
}
