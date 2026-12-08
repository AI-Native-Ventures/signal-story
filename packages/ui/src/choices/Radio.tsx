import { type ForcedState, classes, controlAttributes } from "./shared.ts";
import { type Labelling, useLabelling } from "./labelling.tsx";

export type RadioMarkProps = {
  checked: boolean;
  disabled?: boolean;
  invalid?: boolean;
};

/**
 * The 22 px circle with its dot, drawn without any button around it. A `ChoiceCard` uses it; it is hidden
 * from screen readers because the card around it is the control.
 */
export function RadioMark({ checked, disabled, invalid }: RadioMarkProps) {
  return (
    <span
      aria-hidden="true"
      className={classes("ss-radio", "ss-radio--mark")}
      data-checked={checked ? "true" : undefined}
      data-disabled={disabled ? "true" : undefined}
      data-invalid={invalid ? "true" : undefined}
    >
      {checked ? <span className="ss-radio__dot" /> : null}
    </span>
  );
}

export type RadioProps = {
  checked: boolean;
  /** Called when it is picked. A radio does not un-pick itself: the screen un-picks it by picking another. */
  onSelect: () => void;
  /** Forwarded to the button, so a screen's own `<label htmlFor>` or `aria-labelledby` can point at it. */
  id?: string;
  disabled?: boolean;
  invalid?: boolean;
  describedBy?: string;
  /** Story-only, see ForcedState. */
  forcedState?: ForcedState;
} & Labelling;

/**
 * One option of a pick-one group, phone only. Space or Enter picks it, like a click.
 * Name it with exactly one of `label` (no visible text), `labelledBy` (text the screen draws) or
 * `visibleLabel` (text drawn here as a real `<label>`, which also picks the option when clicked).
 */
export function Radio({
  checked,
  onSelect,
  id,
  label,
  labelledBy,
  visibleLabel,
  disabled,
  invalid,
  describedBy,
  forcedState,
}: RadioProps) {
  const { attrs, wrap } = useLabelling({ id, label, labelledBy, visibleLabel, disabled });
  return wrap(
    <button
      type="button"
      role="radio"
      aria-checked={checked}
      {...attrs}
      className={classes("ss-radio", "ss-radio--button")}
      data-checked={checked ? "true" : undefined}
      data-disabled={disabled ? "true" : undefined}
      {...controlAttributes({ disabled, invalid, describedBy, forcedState })}
      onClick={() => {
        if (!disabled && !checked) onSelect();
      }}
    >
      {checked ? <span className="ss-radio__dot" /> : null}
    </button>,
  );
}
