// Shared story pieces for the fields family. Not a story file (the name has no ".stories."), so the gallery
// and the visual spec skip it; the story files import it.
import type { ReactNode } from "react";

declare global {
  interface Window {
    /** Counts calls of handlers that must never run on a disabled field. */
    __ssCalls?: number;
  }
}

/** A handler that must not run: it counts the call so a test can assert the count is still 0. */
export function counted(): () => void {
  return () => {
    window.__ssCalls = (window.__ssCalls ?? 0) + 1;
  };
}

/** The padding around a control on the Component states boards (6px each side), kept so a ring or a message fits. */
export const CELL_PADDING = 6;

type CellProps = { height: number; offsetX?: number; children: ReactNode };

/**
 * One cell of the Component states grid: 6px padding, a column that keeps controls at their own width,
 * stretched to the row height. Used where the ref is the cell itself (focus ring, pressed shift, error message).
 * `offsetX` is the fraction of a pixel the cell sits at on the board (see `columnOffset`).
 */
export function Cell({ height, offsetX = 0, children }: CellProps) {
  return (
    <div
      style={{
        boxSizing: "border-box",
        height,
        marginLeft: offsetX,
        padding: CELL_PADDING,
        minWidth: 0,
        display: "flex",
        flexDirection: "column",
        alignItems: "flex-start",
      }}
    >
      {children}
    </div>
  );
}

/** Room around a live story so the 3px ring with its 3px offset is inside the screenshot. */
export function Live({ children }: { children: ReactNode }) {
  return <div style={{ padding: 8, display: "flex", flexDirection: "column", gap: 8 }}>{children}</div>;
}

// The Component states grid is 8 columns of 159.75 with 8px gaps, starting at x = 53, so a cell sits at
// 53 + column * 167.75. Chromium places text at that fractional x, so a story only matches the board pixel for
// pixel when its root sits at the same fraction. Rows all start on whole pixels.
const GRID_START = 53;
const GRID_STEP = 167.75;
export const STATE_COLUMN = {
  default: 0,
  hover: 1,
  focus: 2,
  pressed: 3,
  selected: 4,
  disabled: 5,
  error: 6,
  loading: 7,
} as const;

/** The fraction of a pixel (0, .25, .5 or .75) at which a state's cell starts on the board. */
export function columnOffset(state: keyof typeof STATE_COLUMN): number {
  const x = GRID_START + STATE_COLUMN[state] * GRID_STEP;
  return x - Math.floor(x);
}
