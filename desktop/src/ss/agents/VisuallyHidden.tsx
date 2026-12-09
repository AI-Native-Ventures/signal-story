import type { CSSProperties, ReactNode } from "react";

// Text for assistive technology only: it takes no room and draws nothing. Used where the board draws a short visible word
// ("Open") and a screen reader needs more to tell the controls apart, or where the board draws an empty cell.

// Blockified, as an absolutely positioned box is in a browser, so the name it adds is set apart from the visible word by a space.
const HIDDEN: CSSProperties = {
  display: "inline-block",
  position: "absolute",
  width: "1px",
  height: "1px",
  overflow: "hidden",
  clip: "rect(0, 0, 0, 0)",
  whiteSpace: "nowrap",
};

export function VisuallyHidden({ children }: { children: ReactNode }) {
  return <span style={HIDDEN}>{children}</span>;
}
