import type { CSSProperties, ReactNode } from "react";

export type VisuallyHiddenProps = {
  children: ReactNode;
};

// Blockified, as an absolutely positioned box is in a browser, so the name it adds is set apart from the visible word by a
// space. Inline style, not a class, so the same text is hidden wherever the component is drawn, including a test DOM that
// loads no stylesheet (where a screen reader's name would otherwise run the words together).
const HIDDEN: CSSProperties = {
  display: "inline-block",
  position: "absolute",
  width: "1px",
  height: "1px",
  overflow: "hidden",
  clip: "rect(0, 0, 0, 0)",
  whiteSpace: "nowrap",
};

/**
 * Text for assistive technology only: it takes no room and draws nothing. Use it where the board draws a short visible word
 * ("Open") and a screen reader needs more to tell the controls apart, or where the board draws an empty cell.
 */
export function VisuallyHidden({ children }: VisuallyHiddenProps) {
  return <span style={HIDDEN}>{children}</span>;
}
