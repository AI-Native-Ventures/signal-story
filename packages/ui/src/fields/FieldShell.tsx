import { type ReactNode, useId } from "react";

/** Looks forced for the gallery and the visual tests. Real use never sets this: the browser drives these states. */
export type PreviewState = "hover" | "focus" | "pressed";

export type FieldSurface = "admin" | "phone";

/** Ids that tie a field to its label and its error message. */
export function useFieldIds(idProp?: string) {
  const generated = useId();
  const id = idProp ?? generated;
  return { inputId: id, labelId: `${id}-label`, messageId: `${id}-message` };
}

/** The loading ring. Decorative: the control that shows it also sets `aria-busy`. */
export function FieldSpinner() {
  return <span className="ss-field-spinner" aria-hidden="true" />;
}

type FieldMessageProps = { id: string; children: ReactNode };

/** The error line under a field: 13/600 in the danger colour. The field points at it with `aria-describedby`. */
export function FieldMessage({ id, children }: FieldMessageProps) {
  return (
    <span id={id} className="ss-field-message">
      {children}
    </span>
  );
}

type FieldShellProps = {
  surface: FieldSurface;
  /** Visible label above the control. Without one, the control carries `aria-label`. */
  label?: string;
  /** Renders the label as a `<label for>` when set, as a plain span (for `aria-labelledby`) when not. */
  htmlFor?: string;
  labelId?: string;
  error?: string;
  messageId: string;
  /** How the control sits in the column: stretched to the width (text, textarea) or at its own width. */
  align?: "stretch" | "start";
  children: ReactNode;
};

/** The column around a control: optional label, the control, optional error message. */
export function FieldShell({
  surface,
  label,
  htmlFor,
  labelId,
  error,
  messageId,
  align = "stretch",
  children,
}: FieldShellProps) {
  return (
    <div className="ss-field" data-surface={surface} data-align={align}>
      {label ? (
        htmlFor ? (
          <label className="ss-field-label" htmlFor={htmlFor} id={labelId}>
            {label}
          </label>
        ) : (
          <span className="ss-field-label" id={labelId}>
            {label}
          </span>
        )
      ) : null}
      {children}
      {error ? <FieldMessage id={messageId}>{error}</FieldMessage> : null}
    </div>
  );
}
