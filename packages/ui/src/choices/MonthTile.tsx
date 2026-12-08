import type { MouseEvent, ReactNode } from "react";
import { type ForcedState, classes } from "./shared.ts";

export type MonthTileProps = {
  /** What the tile shows, for example "Jan". */
  label: string;
  /** The full name for screen readers, for example "January 2026". Defaults to the label. */
  name?: string;
  /** Where the tile goes. Dropped while the month is unavailable. */
  href: string;
  /** The month the screen is on now (this month): accent fill, taller and larger text. Sets `aria-current="date"`. */
  selected?: boolean;
  /** A month with nothing to open: plain muted text, no box, not a link you can follow. */
  unavailable?: boolean;
  onClick?: (event: MouseEvent<HTMLElement>) => void;
  /** Story-only, see ForcedState. */
  forcedState?: ForcedState;
};

/**
 * A month in the month picker (phone). It is a link: the screen opens that month's posts. Default and unavailable are 48
 * high with radius 12, the selected month is 56 high with radius 14 (as client/Months draws it). An unavailable month keeps
 * its place in the grid but cannot be followed (no `href`, `aria-disabled`).
 */
export function MonthTile({ label, name, href, selected = false, unavailable = false, onClick, forcedState }: MonthTileProps) {
  return (
    <a
      className={classes("ss-month-tile", selected && !unavailable && "ss-month-tile--selected")}
      href={unavailable ? undefined : href}
      role={unavailable ? "link" : undefined}
      aria-label={name}
      aria-current={selected && !unavailable ? "date" : undefined}
      aria-disabled={unavailable ? "true" : undefined}
      data-ss-state={forcedState}
      onClick={(event) => {
        if (unavailable) {
          event.preventDefault();
          return;
        }
        onClick?.(event);
      }}
    >
      {label}
    </a>
  );
}

export type MonthGridProps = {
  /** The year above the tiles, for example "2026". Names the list for screen readers. */
  year: string;
  /** The tiles: twelve `MonthTile`s. */
  children: ReactNode[];
  /** For the heading id when more than one grid is on a screen. Defaults to the year. */
  id?: string;
};

/** A year heading and its months in four columns. A list of links, named by the year. */
export function MonthGrid({ year, children, id }: MonthGridProps) {
  const headingId = `ss-month-grid-${id ?? year}`;
  return (
    <div className="ss-month-grid">
      <span id={headingId} className="ss-month-grid__year">
        {year}
      </span>
      <ul className="ss-month-grid__tiles" aria-labelledby={headingId}>
        {children.map((child, index) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: the twelve months never reorder
          <li key={index} className="ss-month-grid__item">
            {child}
          </li>
        ))}
      </ul>
    </div>
  );
}
