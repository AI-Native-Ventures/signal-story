import { type ReactNode, useCallback, useEffect } from "react";
import {
  keepFirstRun,
  stopFirstRun,
  useAppComputerServices,
} from "../shell/appServices.ts";
import { GateStages } from "./GateStages.tsx";
import { SignInPage } from "./SignInPage.tsx";
import { UnreachablePage } from "./UnreachablePage.tsx";
import { signalStorySignInEnabled, useSignInState } from "./ssSession.ts";

function Gate({ children }: { children: ReactNode }) {
  const { state, flow } = useSignInState();
  const services = useAppComputerServices();
  const recheck = useCallback(() => void flow.recheck(), [flow]);
  // The heartbeat the first run started belongs to the app: it stops when the app goes.
  useEffect(() => stopFirstRun, []);
  return (
    <GateStages
      stage={state.stage}
      services={services}
      onFirstRunFinished={recheck}
      onFirstRunDone={keepFirstRun}
      pages={{ signedOut: <SignInPage />, unreachable: <UnreachablePage /> }}
    >
      {children}
    </GateStages>
  );
}

/**
 * Signal Story sign-in in front of the whole app. A computer that is not signed in sees only the Sign in screen
 * (`#/signin`); after the email link it sees "Set up this computer" (`#/first-run`) when it has no computer row, and
 * the app when it has one. Only the Electron main window is gated: a window without the Signal Story bridge (a plain
 * browser, the mock-bridge test builds, a huddle window) passes straight through.
 */
export function SsAuthGate({ children }: { children: ReactNode }) {
  if (!signalStorySignInEnabled()) return <>{children}</>;
  return <Gate>{children}</Gate>;
}
