import { createFileRoute, useNavigate } from "@tanstack/react-router";
import { useCallback } from "react";
import { SignInGuard } from "@/ss/auth/SignInGuard";
import { SignInPage } from "@/ss/auth/SignInPage";
import { useSignInState } from "@/ss/auth/ssSession";

// The Sign in route. A signed-out computer is held here by SsAuthGate (it shows this same page before the app, and its
// router, exist); the route is also how the app sends someone back to sign in. The root route draws it without the
// Colony shell. A computer that is already signed in has nothing to do here and goes home (SignInGuard).
function SignInRoute() {
  const { state } = useSignInState();
  const navigate = useNavigate();
  const goHome = useCallback(() => {
    void navigate({ to: "/", replace: true });
  }, [navigate]);
  return (
    <SignInGuard stage={state.stage} goHome={goHome}>
      <SignInPage />
    </SignInGuard>
  );
}

export const Route = createFileRoute("/signin")({
  component: SignInRoute,
});
