import { FieldShell, type PreviewState, useFieldIds } from "./FieldShell.tsx";

export type TextFieldProps = {
  /** Visible label above the field (admin: 14/700). */
  label?: string;
  /** Accessible name when there is no visible label. */
  ariaLabel?: string;
  value: string;
  onChange: (value: string) => void;
  /** The message under the field. Setting it marks the field invalid and links the message to it. */
  error?: string;
  disabled?: boolean;
  type?: "text" | "email" | "tel" | "url" | "password";
  placeholder?: string;
  name?: string;
  autoComplete?: string;
  id?: string;
  /** Gallery and tests only: draw a state the browser would otherwise need a pointer or focus for. */
  previewState?: PreviewState;
};

/** The admin text field: 44 high, radius 10, 1px border, 15/500 text. */
export function TextField({
  label,
  ariaLabel,
  value,
  onChange,
  error,
  disabled,
  type = "text",
  placeholder,
  name,
  autoComplete,
  id,
  previewState,
}: TextFieldProps) {
  const ids = useFieldIds(id);
  return (
    <FieldShell
      surface="admin"
      label={label}
      htmlFor={ids.inputId}
      error={error}
      messageId={ids.messageId}
    >
      <input
        id={ids.inputId}
        className="ss-text-field"
        type={type}
        name={name}
        autoComplete={autoComplete}
        value={value}
        placeholder={placeholder}
        disabled={disabled}
        aria-label={label ? undefined : ariaLabel}
        aria-invalid={error ? true : undefined}
        aria-describedby={error ? ids.messageId : undefined}
        data-preview={previewState}
        onChange={(event) => onChange(event.target.value)}
      />
    </FieldShell>
  );
}
