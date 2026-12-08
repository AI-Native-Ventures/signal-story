import type { ReactNode } from "react";
import { Icon } from "../icons/Icon.tsx";
import { type ForcedState, classes, controlAttributes } from "./shared.ts";

export type DropdownTriggerProps = {
  /** The current choice, for example "Today" or "Sort: best fit". */
  children: ReactNode;
  /** The menu is open. The menu itself belongs to the screen: the boards never draw one. */
  open?: boolean;
  /** Called when the trigger is pressed. Not called while disabled or loading. */
  onClick: () => void;
  /** What the trigger controls, read by screen readers when the visible text is not enough. */
  label?: string;
  disabled?: boolean;
  /** Replaces the chevron with a spinning ring while the options load. */
  loading?: boolean;
  invalid?: boolean;
  describedBy?: string;
  /** Story-only, see ForcedState. */
  forcedState?: ForcedState;
};

/** The admin dropdown button (date range, sort order): text and a chevron, hairline border, radius 10. */
export function DropdownTrigger({
  children,
  open,
  onClick,
  label,
  disabled,
  loading,
  invalid,
  describedBy,
  forcedState,
}: DropdownTriggerProps) {
  return (
    <button
      type="button"
      aria-haspopup="listbox"
      aria-expanded={open ?? false}
      aria-busy={loading ? "true" : undefined}
      aria-label={label}
      className={classes("ss-dropdown-trigger", loading && "ss-dropdown-trigger--loading")}
      {...controlAttributes({ disabled, invalid, describedBy, forcedState })}
      onClick={() => {
        if (!disabled && !loading) onClick();
      }}
    >
      {children}
      {loading ? (
        <span aria-hidden="true" className="ss-dropdown-trigger__ring" />
      ) : (
        <Icon name="chevron-down" size={14} />
      )}
    </button>
  );
}
