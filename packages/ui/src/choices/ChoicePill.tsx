import type { ReactNode } from "react";
import { type ForcedState, type Surface, classes, controlAttributes } from "./shared.ts";

type ChoicePillBase = {
  surface: Surface;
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
 * A toggle (`selected` and `onChange`) or an action (`onPress`). An action pill looks like an idle pill but is a plain
 * button: it has no `aria-pressed`, so a screen reader does not announce a toggle that never turns on ("Add a type").
 */
export type ChoicePillProps = ChoicePillBase &
  (
    | {
        selected: boolean;
        /** Called with the new value. Not called while disabled. */
        onChange: (selected: boolean) => void;
        onPress?: undefined;
      }
    | {
        selected?: undefined;
        onChange?: undefined;
        /** Called on a click, Space or Enter. Not called while disabled. */
        onPress: () => void;
      }
  );

/**
 * A rounded choice chip. Admin: 38 px, ink fill when picked. Phone: 44 px, peach fill and orange outline
 * when picked. A toggle button: Space or Enter flips it, like a tap. With `onPress` it is a plain button instead.
 */
export function ChoicePill({
  surface,
  selected,
  onChange,
  onPress,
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
      aria-pressed={onPress ? undefined : selected}
      className={classes("ss-choice-pill", `ss-choice-pill--${surface}`, fill && "ss-choice-pill--fill")}
      {...controlAttributes({ disabled, invalid, describedBy, forcedState })}
      onClick={() => {
        if (disabled) return;
        if (onPress) onPress();
        else onChange(!selected);
      }}
    >
      {children}
    </button>
  );
}
