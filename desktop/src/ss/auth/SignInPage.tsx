import { useSignInState } from "./ssSession.ts";
import "./ssStyles.ts";
import { SignInScreen } from "../screens/SignIn.tsx";

/**
 * The Sign in route: the pure SignInScreen fed by the sign-in flow. It is a page on its own (no Colony shell around
 * it), so a signed-out computer sees nothing but the sign-in card.
 */
export function SignInPage() {
  const { state, flow } = useSignInState();
  return (
    <SignInScreen
      vm={state.vm}
      onSubmit={(email) => void flow.submit(email)}
      onResend={() => void flow.resend()}
      onDifferentEmail={() => flow.differentEmail()}
      onNewLink={() => flow.newLink()}
    />
  );
}
