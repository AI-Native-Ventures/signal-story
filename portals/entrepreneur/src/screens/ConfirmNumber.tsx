import { CodeStep, type CodeStepProps } from "./CodeStep.tsx";
import type { ConfirmNumberVm } from "./ConfirmNumber.vm.ts";

export type ConfirmNumberScreenProps = Omit<CodeStepProps, "vm"> & {
  vm: ConfirmNumberVm;
};

/** entrepreneur/Code: confirm the number. The back arrow goes to "About you". */
export function ConfirmNumberScreen(props: ConfirmNumberScreenProps) {
  return <CodeStep {...props} />;
}
