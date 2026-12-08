import { type ForcedState, type Surface, classes, controlAttributes } from "./shared.ts";

export type SwitchProps = {
  surface: Surface;
  checked: boolean;
  /** Called with the new value. Not called while disabled. */
  onChange: (checked: boolean) => void;
  /** What the switch controls, read by screen readers. The switch has no visible text of its own. */
  label: string;
  disabled?: boolean;
  /** Story-only, see ForcedState. */
  forcedState?: ForcedState;
};

/** On or off. Admin 40 x 24, phone 52 x 32. Space and Enter toggle it, like a click. */
export function Switch({ surface, checked, onChange, label, disabled, forcedState }: SwitchProps) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      className={classes("ss-switch", `ss-switch--${surface}`)}
      {...controlAttributes({ disabled, forcedState })}
      onClick={() => {
        if (!disabled) onChange(!checked);
      }}
    >
      <span className="ss-switch__knob" />
    </button>
  );
}
