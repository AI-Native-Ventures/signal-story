import type { ReactNode } from "react";

export type ChoiceErrorProps = {
  /** Put the same id in the control's `describedBy`, so a screen reader reads the message with the control. */
  id: string;
  children: ReactNode;
};

/** The red message under a choice control that is in its error state (for example "Pick one"). */
export function ChoiceError({ id, children }: ChoiceErrorProps) {
  return (
    <span id={id} className="ss-choice-error">
      {children}
    </span>
  );
}
