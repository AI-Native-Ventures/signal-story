import { CodeStep, type CodeStepProps } from "./CodeStep.tsx";
import type { SignCodeVm } from "./SignCode.vm.ts";

export type SignCodeScreenProps = Omit<CodeStepProps, "vm"> & {
  vm: SignCodeVm;
};

/** entrepreneur/SignCode: enter the code sent at sign in. The back arrow goes to "Sign in". */
export function SignCodeScreen(props: SignCodeScreenProps) {
  return <CodeStep {...props} />;
}
