import { type ForcedState, controlAttributes } from "./shared.ts";

export type FilterChipProps = {
  label: string;
  /** How many items the filter holds, shown after the label ("Today 5"). */
  count?: number | string;
  /** The filter is on. */
  selected: boolean;
  /** Called with the new value. Not called while disabled. */
  onChange: (selected: boolean) => void;
  disabled?: boolean;
  /** Story-only, see ForcedState. */
  forcedState?: ForcedState;
};

/** An admin filter pill with a count. A toggle button: Space or Enter flips it, like a click. */
export function FilterChip({ label, count, selected, onChange, disabled, forcedState }: FilterChipProps) {
  return (
    <button
      type="button"
      aria-pressed={selected}
      className="ss-filter-chip"
      {...controlAttributes({ disabled, forcedState })}
      onClick={() => {
        if (!disabled) onChange(!selected);
      }}
    >
      {label}
      {count === undefined ? null : <span className="ss-filter-chip__count">{count}</span>}
    </button>
  );
}
