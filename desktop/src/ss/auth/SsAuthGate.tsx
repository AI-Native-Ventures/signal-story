import { t } from "@signal-story/i18n";
import { type ReactNode, useLayoutEffect } from "react";
import { FirstRunPage } from "./FirstRunPage.tsx";
import { SignInPage } from "./SignInPage.tsx";
import { UnreachablePage } from "./UnreachablePage.tsx";
import { signalStorySignInEnabled, useSignInState } from "./ssSession.ts";

/** The hash the app's router uses for each place this gate shows, so the address always says where the person is. */
const SIGN_IN_HASH = "#/signin";
const FIRST_RUN_HASH = "#/first-run";

function showHash(hash: string) {
  if (window.location.hash === hash) return;
  window.history.replaceState(window.history.state, "", hash);
}

function leaveGateHash() {
  const { hash } = window.location;
  if (hash === SIGN_IN_HASH || hash === FIRST_RUN_HASH) showHash("#/");
}

function Gate({ children }: { children: ReactNode }) {
  const { state } = useSignInState();
  const { stage } = state;

  useLayoutEffect(() => {
    if (stage === "signed-out") showHash(SIGN_IN_HASH);
    else if (stage === "first-run") showHash(FIRST_RUN_HASH);
    else if (stage === "signed-in") leaveGateHash();
  }, [stage]);

  if (stage === "checking") {
    // Blank on the page colour while the relay is asked; the text is for a screen reader.
    return (
      <div
        role="status"
        aria-busy="true"
        data-testid="ss-checking"
        style={{ minHeight: "100vh", background: "var(--ss-color-page)" }}
      >
        <span
          style={{
            position: "absolute",
            width: 1,
            height: 1,
            overflow: "hidden",
            clip: "rect(0 0 0 0)",
          }}
        >
          {t("signIn.checking")}
        </span>
      </div>
    );
  }
  if (stage === "signed-out") return <SignInPage />;
  if (stage === "first-run") return <FirstRunPage />;
  if (stage === "unreachable") return <UnreachablePage />;
  return <>{children}</>;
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
