// Who is signed in: GET /api/ss/team/me, kept in one small store the router guard and the screens both read.
//
//   const state = useSession();   // { status: "unknown" | "signedIn" | "signedOut", session? }
//
// The store asks the server once (ensure) and keeps the answer; clear() is what a 401 does (api.ts), refresh() is what a
// screen calls after something changed the person (signing the agreement, a new nextStep). Only the server's answer is
// kept: nothing here is written to localStorage, so a signed out phone shows no private data.
import { createContext, createElement, useContext, useSyncExternalStore } from "react";
import type { ReactNode } from "react";
import { ApiError, teamApi } from "./api.ts";
import type { NextStep } from "./guards.ts";

/** GET /api/ss/team/me (crates/buzz-relay/src/ss/entrepreneurs/auth.rs). */
export type Session = {
  id: string;
  name: string;
  status: string;
  nextStep: NextStep;
  language: string;
  /** A newer agreement version waits for this (working people keep their calls until they sign). */
  needsSignature?: boolean;
  notifyWhatsapp?: boolean;
  /** The first-visit tips already seen, by screen name. */
  tipsSeen?: string[];
};

export type SessionState =
  | { status: "unknown" }
  | { status: "signedOut" }
  | { status: "signedIn"; session: Session };

export type SessionStore = {
  get(): SessionState;
  subscribe(listener: () => void): () => void;
  /** The state, asking the server first when it has not been asked yet. A 401 is "signed out", any other failure throws. */
  ensure(): Promise<SessionState>;
  /** Ask the server again and keep the answer. */
  refresh(): Promise<SessionState>;
  /** Forget the person (a 401, a sign out). */
  clear(): void;
};

export function createSessionStore(load: () => Promise<Session>): SessionStore {
  let state: SessionState = { status: "unknown" };
  let inFlight: Promise<SessionState> | null = null;
  const listeners = new Set<() => void>();
  const set = (next: SessionState) => {
    state = next;
    for (const listener of [...listeners]) listener();
  };

  const refresh = (): Promise<SessionState> => {
    // One request at a time: a second caller shares the first one's answer.
    inFlight ??= (async () => {
      try {
        set({ status: "signedIn", session: await load() });
      } catch (error) {
        if (error instanceof ApiError && error.status === 401) set({ status: "signedOut" });
        else throw error;
      } finally {
        inFlight = null;
      }
      return state;
    })();
    return inFlight;
  };

  return {
    get: () => state,
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    ensure: () => (state.status === "unknown" ? refresh() : Promise.resolve(state)),
    refresh,
    clear: () => set({ status: "signedOut" }),
  };
}

/** The app's session: asks GET /me and treats its 401 as an answer (the router sends a signed out person on). */
export const sessionStore: SessionStore = createSessionStore(() => teamApi.get<Session>("/me", { handle401: false }));

/**
 * What a 401 on any call does: forget the person, then go to sign in. `navigate` is the router's. Set once at start:
 * `setSignedOutHandler(() => handleSignedOut(sessionStore, (to) => router.navigate({ to })))`.
 */
export function handleSignedOut(store: SessionStore, navigate: (to: string) => unknown): void {
  store.clear();
  void navigate("/sign-in");
}

const SessionContext = createContext<SessionStore>(sessionStore);

/** Give the screens below a store (the app's own is the default; a test passes a fake). */
export function SessionProvider({ store, children }: { store: SessionStore; children?: ReactNode }) {
  return createElement(SessionContext.Provider, { value: store }, children);
}

/** The current session state, redrawn when it changes. */
export function useSession(): SessionState {
  const store = useContext(SessionContext);
  return useSyncExternalStore(store.subscribe, store.get, store.get);
}
