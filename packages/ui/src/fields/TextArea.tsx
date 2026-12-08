import { FieldShell, type FieldSurface, type PreviewState, useFieldIds } from "./FieldShell.tsx";

export type TextAreaProps = {
  label?: string;
  ariaLabel?: string;
  value: string;
  onChange: (value: string) => void;
  /** Admin: 88 high, radius 10, 15/400. Phone: 96 high, radius 14, 16/400. */
  surface?: FieldSurface;
  error?: string;
  disabled?: boolean;
  placeholder?: string;
  rows?: number;
  id?: string;
  previewState?: PreviewState;
};

/** A multi-line field. It does not resize: the height is the designed one. */
export function TextArea({
  label,
  ariaLabel,
  value,
  onChange,
  surface = "admin",
  error,
  disabled,
  placeholder,
  rows,
  id,
  previewState,
}: TextAreaProps) {
  const ids = useFieldIds(id);
  return (
    <FieldShell
      surface={surface}
      label={label}
      htmlFor={ids.inputId}
      error={error}
      messageId={ids.messageId}
    >
      <textarea
        id={ids.inputId}
        className="ss-text-area"
        data-surface={surface}
        rows={rows}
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
