import type { ReactNode } from "react";
import { Icon } from "../icons/Icon.tsx";
import { FieldShell, FieldSpinner, type PreviewState, useFieldIds } from "./FieldShell.tsx";

export type SelectFieldProps = {
  /** The current choice, drawn in the trigger. */
  children: ReactNode;
  /** Visible label above the trigger. Without it, `ariaLabel` names the trigger. */
  label?: string;
  ariaLabel?: string;
  onClick?: () => void;
  /** Whether the list the trigger opens is showing. The list itself is the caller's. */
  expanded?: boolean;
  /** The id of the list the trigger opens. */
  listboxId?: string;
  error?: string;
  disabled?: boolean;
  /** Shows the ring in place of the chevron and sets `aria-busy`. */
  loading?: boolean;
  id?: string;
  previewState?: PreviewState;
};

/**
 * The admin select: a 36 high trigger that shows the current choice and a chevron. It is the closed
 * half of a select-only combobox; the list that it opens is not drawn on any board and is not part of this task.
 */
export function SelectField({
  children,
  label,
  ariaLabel,
  onClick,
  expanded = false,
  listboxId,
  error,
  disabled,
  loading,
  id,
  previewState,
}: SelectFieldProps) {
  const ids = useFieldIds(id);
  return (
    <FieldShell surface="admin" label={label} labelId={ids.labelId} error={error} messageId={ids.messageId} align="start">
      <button
        id={ids.inputId}
        type="button"
        role="combobox"
        className="ss-select-field"
        aria-haspopup="listbox"
        aria-expanded={expanded}
        aria-controls={listboxId}
        aria-label={label ? undefined : ariaLabel}
        aria-labelledby={label ? `${ids.labelId} ${ids.inputId}` : undefined}
        aria-invalid={error ? true : undefined}
        aria-describedby={error ? ids.messageId : undefined}
        aria-busy={loading ? true : undefined}
        disabled={disabled}
        data-preview={previewState}
        onClick={onClick}
      >
        {children}
        {loading ? <FieldSpinner /> : <Icon name="chevron-down" size={14} />}
      </button>
    </FieldShell>
  );
}
