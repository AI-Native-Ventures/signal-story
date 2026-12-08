import { Icon } from "../icons/Icon.tsx";
import { type ForcedState, type Surface, classes, controlAttributes } from "./shared.ts";
import { type Labelling, useLabelling } from "./labelling.tsx";

export type CheckboxProps = {
  surface: Surface;
  checked: boolean;
  /** Called with the new value. Not called while disabled. */
  onChange: (checked: boolean) => void;
  /** Forwarded to the button, so a screen's own `<label htmlFor>` or `aria-labelledby` can point at it. */
  id?: string;
  disabled?: boolean;
  /** Error state: red outline. Pair with a `ChoiceError` and pass its id as `describedBy`. */
  invalid?: boolean;
  describedBy?: string;
  /** Story-only, see ForcedState. */
  forcedState?: ForcedState;
} & Labelling;

/** The check inside the box: 14px on admin, 18px on phone (the Icon's check is drawn with the heavy 2.5 stroke). */
const TICK_SIZE = { admin: 14, phone: 18 } as const;

/**
 * Tick box. Admin 20 px (radius 6), phone 28 px (radius 8). Space toggles it, like a click.
 * Name it with exactly one of `label` (no visible text), `labelledBy` (text the screen draws) or
 * `visibleLabel` (text drawn here as a real `<label>`, which also toggles the box when clicked).
 */
export function Checkbox({
  surface,
  checked,
  onChange,
  id,
  label,
  labelledBy,
  visibleLabel,
  disabled,
  invalid,
  describedBy,
  forcedState,
}: CheckboxProps) {
  const { attrs, wrap } = useLabelling({ id, label, labelledBy, visibleLabel, disabled });
  return wrap(
    <button
      type="button"
      role="checkbox"
      aria-checked={checked}
      {...attrs}
      className={classes("ss-checkbox", `ss-checkbox--${surface}`)}
      {...controlAttributes({ disabled, invalid, describedBy, forcedState })}
      onClick={() => {
        if (!disabled) onChange(!checked);
      }}
    >
      {checked ? <Icon name="check" size={TICK_SIZE[surface]} /> : null}
    </button>,
  );
}
