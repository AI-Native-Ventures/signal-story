import type { ClipboardEvent, FocusEvent, KeyboardEvent, Ref } from "react";
import type { PreviewState } from "./FieldShell.tsx";

export type CodeDigitStatus = "default" | "confirmed" | "error";

export type CodeDigitProps = {
  /** One digit, or "" for an empty box. */
  value: string;
  ariaLabel: string;
  status?: CodeDigitStatus;
  /** The box that takes the next digit: 2px ink border. */
  current?: boolean;
  disabled?: boolean;
  /** Id of the message that explains an error. */
  describedBy?: string;
  autoComplete?: string;
  /** Roving tab stop: `0` for the one box a Tab lands on, `-1` for the rest. Omit it for a box on its own. */
  tabIndex?: 0 | -1;
  inputRef?: Ref<HTMLInputElement>;
  onChange?: (raw: string) => void;
  onKeyDown?: (event: KeyboardEvent<HTMLInputElement>) => void;
  onPaste?: (event: ClipboardEvent<HTMLInputElement>) => void;
  onFocus?: (event: FocusEvent<HTMLInputElement>) => void;
  onBlur?: (event: FocusEvent<HTMLInputElement>) => void;
  previewState?: PreviewState;
};

/**
 * One box of a code. On its own it is 50 wide (phone.field.code-digit); inside `OtpField` it grows
 * to share the row. A confirmed box is read-only.
 */
export function CodeDigit({
  value,
  ariaLabel,
  status = "default",
  current,
  disabled,
  describedBy,
  autoComplete = "off",
  tabIndex,
  inputRef,
  onChange,
  onKeyDown,
  onPaste,
  onFocus,
  onBlur,
  previewState,
}: CodeDigitProps) {
  return (
    <input
      ref={inputRef}
      className="ss-code-digit"
      type="text"
      inputMode="numeric"
      pattern="[0-9]*"
      autoComplete={autoComplete}
      tabIndex={tabIndex}
      value={value}
      disabled={disabled}
      readOnly={status === "confirmed"}
      aria-label={ariaLabel}
      aria-invalid={status === "error" ? true : undefined}
      aria-describedby={status === "error" ? describedBy : undefined}
      data-status={status}
      data-current={current ? "true" : undefined}
      data-preview={previewState}
      onChange={(event) => onChange?.(event.target.value)}
      onKeyDown={onKeyDown}
      onPaste={onPaste}
      onFocus={onFocus}
      onBlur={onBlur}
    />
  );
}
