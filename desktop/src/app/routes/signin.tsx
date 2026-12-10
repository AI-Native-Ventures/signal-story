import { createFileRoute } from "@tanstack/react-router";
import { SignInPage } from "@/ss/auth/SignInPage";

// The Sign in route. A signed-out computer is held here by SsAuthGate (it shows this same page before the app, and its
// router, exist); the route is also how the app sends someone back to sign in. The root route draws it without the
// Colony shell.
export const Route = createFileRoute("/signin")({
  component: SignInPage,
});
