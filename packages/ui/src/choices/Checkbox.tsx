import { Icon } from "../icons/Icon.tsx";
import { type ForcedState, type Surface, classes, controlAttributes } from "./shared.ts";

export type CheckboxProps = {
  surface: Surface;
  checked: boolean;
  /** Called with the new value. Not called while disabled. */
  onChange: (checked: boolean) => void;
  /** What ticking it means, read by screen readers. Visible text next to the box is the screen's own. */
  label: string;
  disabled?: boolean;
  /** Error state: red outline. Pair with a `ChoiceError` and pass its id as `describedBy`. */
  invalid?: boolean;
  describedBy?: string;
  /** Story-only, see ForcedState. */
  forcedState?: ForcedState;
};

/** The check inside the box: 14px on admin, 18px on phone (the Icon's check is drawn with the heavy 2.5 stroke). */
const TICK_SIZE = { admin: 14, phone: 18 } as const;

/** Tick box. Admin 20 px (radius 6), phone 28 px (radius 8). Space toggles it, like a click. */
export function Checkbox({
  surface,
  checked,
  onChange,
  label,
  disabled,
  invalid,
  describedBy,
  forcedState,
}: CheckboxProps) {
  return (
    <button
      type="button"
      role="checkbox"
      aria-checked={checked}
      aria-label={label}
      className={classes("ss-checkbox", `ss-checkbox--${surface}`)}
      {...controlAttributes({ disabled, invalid, describedBy, forcedState })}
      onClick={() => {
        if (!disabled) onChange(!checked);
      }}
    >
      {checked ? <Icon name="check" size={TICK_SIZE[surface]} /> : null}
    </button>
  );
}
