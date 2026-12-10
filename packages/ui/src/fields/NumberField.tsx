import { FieldShell, type PreviewState, useFieldIds } from "./FieldShell.tsx";

export type NumberFieldProps = {
  /** Accessible name. The board draws no visible label: the sentence next to the field says what it is. */
  ariaLabel: string;
  /** Text, not a number: the boards show "R1,500" and "08:00" in these fields. */
  value: string;
  onChange: (value: string) => void;
  /**
   * The person is done with the text: the field lost focus, or Enter was pressed. Called with the text as it stands. Save here,
   * not in `onChange`, so a half-typed value ("9" on the way to "90") is never saved.
   */
  onCommit?: (value: string) => void;
  /** Escape was pressed: the person wants the text they started from back. The field does not change its own text; set `value`. */
  onCancel?: () => void;
  /** 64 for a plain count, 120 for money and times. */
  width?: 64 | 120;
  error?: string;
  disabled?: boolean;
  /** Shows the value and takes no typing (it is drawn as an editable field, but nothing can change it yet). */
  readOnly?: boolean;
  inputMode?: "numeric" | "decimal" | "text";
  id?: string;
  previewState?: PreviewState;
};

/** The admin inline number field: 40 high, 15/700, centred, right of a sentence. */
export function NumberField({
  ariaLabel,
  value,
  onChange,
  onCommit,
  onCancel,
  width = 64,
  error,
  disabled,
  readOnly,
  inputMode = "numeric",
  id,
  previewState,
}: NumberFieldProps) {
  const ids = useFieldIds(id);
  return (
    <FieldShell surface="admin" error={error} messageId={ids.messageId} align="start">
      <input
        id={ids.inputId}
        className="ss-number-field"
        type="text"
        inputMode={inputMode}
        data-width={width === 120 ? "wide" : "default"}
        value={value}
        disabled={disabled}
        readOnly={readOnly}
        aria-label={ariaLabel}
        aria-invalid={error ? true : undefined}
        aria-describedby={error ? ids.messageId : undefined}
        data-preview={previewState}
        onChange={(event) => onChange(event.target.value)}
        onBlur={onCommit ? (event) => onCommit(event.target.value) : undefined}
        onKeyDown={
          onCommit || onCancel
            ? (event) => {
                if (event.key === "Enter") onCommit?.(event.currentTarget.value);
                else if (event.key === "Escape") onCancel?.();
              }
            : undefined
        }
      />
    </FieldShell>
  );
}
