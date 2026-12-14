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
  let inFlight: Promise<SessionState> | undefined;
  // Bumped by clear(): an answer that was asked for before a clear() is stale and is dropped (Review-Proven Rule 2). Without
  // it a /me that was in flight when a 401 or a sign out cleared the session would sign the person back in.
  let generation = 0;
  const listeners = new Set<() => void>();
  const set = (next: SessionState) => {
    state = next;
    for (const listener of [...listeners]) listener();
  };

  const refresh = (): Promise<SessionState> => {
    // One request at a time: a second caller shares the first one's answer.
    if (inFlight !== undefined) return inFlight;
    const asked = generation;
    let mine: Promise<SessionState> | undefined;
    mine = (async () => {
      try {
        const session = await load();
        if (asked === generation) set({ status: "signedIn", session });
      } catch (error) {
        // A failure of a stale request says nothing about the person now.
        if (asked === generation) {
          if (error instanceof ApiError && error.status === 401) set({ status: "signedOut" });
          else throw error;
        }
      } finally {
        if (inFlight === mine) inFlight = undefined;
      }
      return state;
    })();
    inFlight = mine;
    return mine;
  };

  return {
    get: () => state,
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    ensure: () => (state.status === "unknown" ? refresh() : Promise.resolve(state)),
    refresh,
    clear() {
      generation += 1;
      inFlight = undefined;
      set({ status: "signedOut" });
    },
  };
}

/**
 * The app's session store: asks GET /me and treats its 401 as an answer (`handle401: false`), because the router guard decides
 * where a signed out person goes; the signed-out handler is for a 401 on any other call. createPortalApp (app.tsx) is the one
 * place that builds it, for main.tsx and for the tests.
 */
export function createTeamSessionStore(): SessionStore {
  return createSessionStore(() => teamApi.get<Session>("/me", { handle401: false }));
}

/**
 * What a 401 on any call does: forget the person, then go to sign in. `navigate` is the router's. createPortalApp installs it
 * with setSignedOutHandler.
 */
export function handleSignedOut(store: SessionStore, navigate: (to: string) => unknown): void {
  store.clear();
  void navigate("/sign-in");
}

const SessionContext = createContext<SessionStore | null>(null);

/** Give the screens below the app's store. */
export function SessionProvider({ store, children }: { store: SessionStore; children?: ReactNode }) {
  return createElement(SessionContext.Provider, { value: store }, children);
}

/** The current session state, redrawn when it changes. */
export function useSession(): SessionState {
  const store = useContext(SessionContext);
  if (store === null) throw new Error("useSession needs a SessionProvider above it");
  return useSyncExternalStore(store.subscribe, store.get, store.get);
}
