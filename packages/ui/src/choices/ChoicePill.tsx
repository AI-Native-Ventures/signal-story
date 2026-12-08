import type { ReactNode } from "react";
import { type ForcedState, type Surface, classes, controlAttributes } from "./shared.ts";

export type ChoicePillProps = {
  surface: Surface;
  selected: boolean;
  /** Called with the new value. Not called while disabled. */
  onChange: (selected: boolean) => void;
  /** Phone only: stretch to the width of its grid cell (48 px tall pills in a two-column grid). */
  fill?: boolean;
  disabled?: boolean;
  invalid?: boolean;
  describedBy?: string;
  /** Story-only, see ForcedState. */
  forcedState?: ForcedState;
  children: ReactNode;
};

/**
 * A rounded choice chip. Admin: 38 px, ink fill when picked. Phone: 44 px, peach fill and orange outline
 * when picked. A toggle button: Space or Enter flips it, like a tap.
 */
export function ChoicePill({
  surface,
  selected,
  onChange,
  fill,
  disabled,
  invalid,
  describedBy,
  forcedState,
  children,
}: ChoicePillProps) {
  return (
    <button
      type="button"
      aria-pressed={selected}
      className={classes("ss-choice-pill", `ss-choice-pill--${surface}`, fill && "ss-choice-pill--fill")}
      {...controlAttributes({ disabled, invalid, describedBy, forcedState })}
      onClick={() => {
        if (!disabled) onChange(!selected);
      }}
    >
      {children}
    </button>
  );
}
