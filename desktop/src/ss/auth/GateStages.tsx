import { t } from "@signal-story/i18n";
import { type ReactNode, useLayoutEffect } from "react";
import type { ComputerServices } from "../computer/ComputerServices.tsx";
import type { FirstRunDone } from "../computer/firstRun.ts";
import { FirstRunGate } from "./FirstRunGate.tsx";
import type { SignInStage } from "./signInFlow.ts";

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

type StagesProps = {
  stage: SignInStage;
  /** What the first run needs; `undefined` until the app has built it. */
  services: ComputerServices | undefined;
  /** The first run has made the computer row: ask the gate again. */
  onFirstRunFinished: () => void;
  onFirstRunDone?: (done: FirstRunDone) => void;
  /** The Sign in page and the page for a relay that cannot be reached. */
  pages: { signedOut: ReactNode; unreachable: ReactNode };
  children: ReactNode;
};

/** What the gate shows for each stage, and the address that says so. Separate from the hook so a test can drive each stage. */
export function GateStages({
  stage,
  services,
  onFirstRunFinished,
  onFirstRunDone,
  pages,
  children,
}: StagesProps) {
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
  if (stage === "signed-out") return <>{pages.signedOut}</>;
  if (stage === "first-run")
    return (
      <FirstRunGate
        services={services}
        onFinished={onFirstRunFinished}
        onDone={onFirstRunDone}
      />
    );
  if (stage === "unreachable") return <>{pages.unreachable}</>;
  return <>{children}</>;
}
