import { type ForcedState, controlAttributes } from "./shared.ts";

export type DayTileProps = {
  /** Top line, for example "Wed" or "Today". */
  weekday: string;
  /** Bottom line, for example "9". */
  date: string;
  selected: boolean;
  /** Called with the new value. Not called while disabled. */
  onChange: (selected: boolean) => void;
  disabled?: boolean;
  invalid?: boolean;
  describedBy?: string;
  /** Story-only, see ForcedState. */
  forcedState?: ForcedState;
};

/** A 64 px day picker tile, phone only. A toggle button: Space or Enter flips it, like a tap. */
export function DayTile({
  weekday,
  date,
  selected,
  onChange,
  disabled,
  invalid,
  describedBy,
  forcedState,
}: DayTileProps) {
  return (
    <button
      type="button"
      aria-pressed={selected}
      className="ss-day-tile"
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
