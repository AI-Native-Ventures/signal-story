import type { ReactNode } from "react";
import { type ForcedState, classes, controlAttributes } from "./shared.ts";

export type DayTileProps = {
  /** Top line, for example "Wed" or "Today". */
  weekday: string;
  /** Bottom line, for example "9", or an icon (the "Other" tile shows a calendar). */
  date: ReactNode;
  selected: boolean;
  /** Called with the new value. Not called while disabled. */
  onChange: (selected: boolean) => void;
  /** Share the width of a row of tiles equally instead of the fixed 64 px (the call-back day picker). Still 64 px tall. */
  fill?: boolean;
  disabled?: boolean;
  invalid?: boolean;
  describedBy?: string;
  /** Story-only, see ForcedState. */
  forcedState?: ForcedState;
};

/** A 64 px day picker tile, phone only (`fill` lets a row of them share the width). A toggle button: Space or Enter flips it, like a tap. */
export function DayTile({
  weekday,
  date,
  selected,
  onChange,
  fill,
  disabled,
  invalid,
  describedBy,
  forcedState,
}: DayTileProps) {
  return (
    <button
      type="button"
      aria-pressed={selected}
      className={classes("ss-day-tile", fill && "ss-day-tile--fill")}
      {...controlAttributes({ disabled, invalid, describedBy, forcedState })}
      onClick={() => {
        if (!disabled) onChange(!selected);
      }}
    >
      <span className="ss-day-tile__weekday">{weekday}</span>
      <span className="ss-day-tile__date">{date}</span>
    </button>
  );
}
