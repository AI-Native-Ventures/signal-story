import { type ForcedState, type Surface, classes, controlAttributes } from "./shared.ts";
import { type Labelling, useLabelling } from "./labelling.tsx";

export type SwitchProps = {
  surface: Surface;
  checked: boolean;
  /** Called with the new value. Not called while disabled. */
  onChange: (checked: boolean) => void;
  /** Forwarded to the button, so a screen's own `<label htmlFor>` or `aria-labelledby` can point at it. */
  id?: string;
  disabled?: boolean;
  /**
   * Shows its value and cannot be changed, without the disabled look (it is drawn as the board draws a working switch,
   * and nothing can change it yet). Announced as read only (`aria-readonly`); a click and Space do nothing.
   */
  readOnly?: boolean;
  /** Story-only, see ForcedState. */
  forcedState?: ForcedState;
} & Labelling;

/**
 * On or off. Admin 40 x 24, phone 52 x 32. Space and Enter toggle it, like a click.
 * Name it with exactly one of `label` (no visible text), `labelledBy` (text the screen draws) or
 * `visibleLabel` (text drawn here as a real `<label>`, which also toggles the switch when clicked).
 */
export function Switch({
  surface,
  checked,
  onChange,
  id,
  label,
  labelledBy,
  visibleLabel,
  disabled,
  readOnly,
  forcedState,
}: SwitchProps) {
  const { attrs, wrap } = useLabelling({ id, label, labelledBy, visibleLabel, disabled });
  return wrap(
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      {...attrs}
      className={classes("ss-switch", `ss-switch--${surface}`)}
      {...controlAttributes({ disabled, forcedState })}
      aria-readonly={readOnly ? true : undefined}
      onClick={() => {
        if (!disabled && !readOnly) onChange(!checked);
      }}
    >
      <span className="ss-switch__knob" />
    </button>,
  );
}
