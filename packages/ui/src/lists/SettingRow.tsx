import type { ReactNode } from "react";
import { HairlineRow } from "./HairlineRow.tsx";

export type SettingRowProps = {
  /** Gives the words an id, so a switch in the row can name itself from them (`aria-labelledby`). */
  labelId?: string;
  /** What the setting is: 15/600. */
  label: ReactNode;
  /** A line under the label: 13, muted. */
  note?: ReactNode;
  /** The control, or the value, at the right end. */
  children: ReactNode;
};

/**
 * One setting on an admin Settings card: its words on the left (flexing from 260 wide, wrapping the control under them
 * when the card is narrow), its control on the right, a hairline under. The board's `HairlineRow` with the label set.
 */
export function SettingRow({
  labelId,
  label,
  note,
  children,
}: SettingRowProps) {
  return (
    <HairlineRow surface="admin" wrap>
      <span id={labelId} className="ss-setting-row__label">
        {label}
        {note !== undefined ? (
          <span className="ss-setting-row__note">{note}</span>
        ) : null}
      </span>
      {children}
    </HairlineRow>
  );
}

export type WithUnitProps = {
  /** The words after the control ("minutes", "and 18:00"). With none, the board still draws the 6 px gap. */
  unit?: string;
  children: ReactNode;
};

/** A control with the words beside it, on one line. */
export function WithUnit({ unit = "", children }: WithUnitProps) {
  return (
    <span className="ss-with-unit">
      {children}
      <span className="ss-with-unit__unit">{unit}</span>
    </span>
  );
}
