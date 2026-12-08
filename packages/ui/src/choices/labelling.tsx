import { type ReactElement, type ReactNode, useId } from "react";

/**
 * How a Switch, Checkbox or Radio gets its accessible name. Exactly one of the three, so a screen reader
 * hears the name once:
 *  - `label`: a string used as `aria-label`, for a control with no visible text.
 *  - `labelledBy`: the id of text the screen already draws; the control points at it with `aria-labelledby`.
 *  - `visibleLabel`: text the component draws itself, as a real `<label>` beside the control. Clicking the
 *    text toggles the control, and the text is the only owner of the name.
 */
export type Labelling =
  | { label: string; labelledBy?: undefined; visibleLabel?: undefined }
  | { label?: undefined; labelledBy: string; visibleLabel?: undefined }
  | { label?: undefined; labelledBy?: undefined; visibleLabel: ReactNode };

/** What a component passes after destructuring its props: the union has already been enforced on the public type. */
export type LabellingInput = {
  id?: string;
  disabled?: boolean;
  label?: string;
  labelledBy?: string;
  visibleLabel?: ReactNode;
};

/** The naming attributes for the control, and a `wrap` that adds the visible `<label>` when there is one. */
export function useLabelling(input: LabellingInput) {
  const generated = useId();
  const hasVisible = input.visibleLabel !== undefined && input.visibleLabel !== null;
  const id = input.id ?? (hasVisible ? generated : undefined);
  const attrs = {
    id,
    "aria-label": input.label,
    "aria-labelledby": input.labelledBy,
  };
  function wrap(control: ReactElement): ReactElement {
    if (!hasVisible) return control;
    return (
      <span className="ss-labelled">
        {control}
        <label htmlFor={id} className="ss-labelled__text" data-disabled={input.disabled ? "true" : undefined}>
          {input.visibleLabel}
        </label>
      </span>
    );
  }
  return { attrs, wrap };
}
