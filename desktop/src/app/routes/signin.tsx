import { createFileRoute, useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";
import { SignInPage } from "@/ss/auth/SignInPage";
import { useSignInState } from "@/ss/auth/ssSession";

// The Sign in route. A signed-out computer is held here by SsAuthGate (it shows this same page before the app, and its
// router, exist); the route is also how the app sends someone back to sign in. The root route draws it without the
// Colony shell. A computer that is already signed in has nothing to do here and goes home.
function SignInRoute() {
  const { state } = useSignInState();
  const navigate = useNavigate();
  const signedIn = state.stage === "signed-in";
  useEffect(() => {
    if (signedIn) void navigate({ to: "/", replace: true });
  }, [signedIn, navigate]);
  if (signedIn) return null;
  return <SignInPage />;
}

export const Route = createFileRoute("/signin")({
  component: SignInRoute,
});
