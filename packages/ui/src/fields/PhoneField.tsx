import { FieldShell, type PreviewState, useFieldIds } from "./FieldShell.tsx";

export type PhoneFieldProps = {
  /** Visible label above the field (phone: 15/600). */
  label?: string;
  ariaLabel?: string;
  value: string;
  onChange: (value: string) => void;
  /** `large` is the client sign-in field: same box, 20/600 type. */
  size?: "default" | "large";
  error?: string;
  disabled?: boolean;
  type?: "text" | "email" | "tel" | "url";
  placeholder?: string;
  name?: string;
  autoComplete?: string;
  id?: string;
  previewState?: PreviewState;
};

/** The phone text field: 52 high, radius 14, 1.5px border, 17/500 text. */
export function PhoneField({
  label,
  ariaLabel,
  value,
  onChange,
  size = "default",
  error,
  disabled,
  type = "text",
  placeholder,
  name,
  autoComplete,
  id,
  previewState,
}: PhoneFieldProps) {
  const ids = useFieldIds(id);
  return (
    <FieldShell
      surface="phone"
      label={label}
      htmlFor={ids.inputId}
      error={error}
      messageId={ids.messageId}
    >
      <input
        id={ids.inputId}
        className="ss-phone-field"
        data-size={size}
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
