import { Children, type CSSProperties, type ReactNode } from "react";

// A row of stat tiles that wraps and stays level: every tile fills its slot to the height of the row. The library tile sets
// no width or height of its own, so each one sits in a one-column grid (a grid item stretches by default) with the
// board's 200 basis. Used by Posts, the posting queue, the revenue screens and the leaving and credits screens.

const ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
};
const SLOT: CSSProperties = {
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr)",
  flex: "1 1 200px",
  minWidth: 0,
};

/** The tiles (`StatTile`s) as children, one slot each. */
export function StatTileRow({ children }: { children: ReactNode }) {
  return (
    <div style={ROW}>
      {Children.toArray(children).map((tile, index) => (
        // The order never changes under a given view model, so the position is the identity.
        // biome-ignore lint/suspicious/noArrayIndexKey: fixed positions
        <div key={index} style={SLOT}>
          {tile}
        </div>
      ))}
    </div>
  );
}
