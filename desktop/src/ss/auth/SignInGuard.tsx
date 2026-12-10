import { type ReactNode, useEffect } from "react";
import type { SignInStage } from "./signInFlow.ts";

/**
 * The Sign in route's one rule: a computer that is already signed in has nothing to do there, so it goes home instead
 * (`goHome` replaces the history entry, so Back does not return to Sign in). Any other stage shows the page.
 */
export function SignInGuard({
  stage,
  goHome,
  children,
}: {
  stage: SignInStage;
  goHome: () => void;
  children: ReactNode;
}) {
  const signedIn = stage === "signed-in";
  useEffect(() => {
    if (signedIn) goHome();
  }, [signedIn, goHome]);
  return signedIn ? null : <>{children}</>;
}
