import {
  Button,
  type ButtonSize,
  type ButtonVariant,
  VisuallyHidden,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import { useGuardedAction } from "../shared/useGuardedAction.ts";

// A button that runs one action at a time (a double press sends once) and says so when it fails. The action may be async: the
// button shows its ring until it settles. A failure is shown under the button until the next try.

const FAILED: CSSProperties = {
  display: "block",
  marginTop: "var(--ss-space-4)",
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-danger)",
  whiteSpace: "normal",
};

export type GuardedButtonProps = {
  /** The visible words. */
  label: string;
  /** What the action is called in the log if it fails. */
  logLabel: string;
  /** Said under the button when the action fails. */
  failedText: string;
  /** Read by screen readers after the label, to say which row it is for ("Sbu's Car Wash"). Not drawn. */
  forName?: string;
  size?: ButtonSize;
  variant?: ButtonVariant;
  disabled?: boolean;
  onRun?: () => Promise<void> | void;
};

export function GuardedButton({
  label,
  logLabel,
  failedText,
  forName,
  size = "admin-34",
  variant = "secondary",
  disabled = false,
  onRun,
}: GuardedButtonProps) {
  const action = useGuardedAction(onRun, logLabel);
  return (
    <>
      <Button
        size={size}
        variant={variant}
        loading={action.pending}
        disabled={disabled}
        onClick={() => action.run()}
      >
        {label}
        {forName ? <VisuallyHidden>{forName}</VisuallyHidden> : null}
      </Button>
      {action.failed ? (
        <span role="alert" style={FAILED}>
          {failedText}
        </span>
      ) : null}
    </>
  );
}
