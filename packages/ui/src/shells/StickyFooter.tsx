import type { ReactNode } from "react";

export type StickyFooterProps = {
  /** The screen's actions. */
  children: ReactNode;
  /** `column` (default) stacks the actions: a primary button, then perhaps a text button. `row` is the chat composer and the call controls. */
  direction?: "column" | "row";
  /** Space between the children: 4 for stacked actions (default), 10 for the chat footers. `none` for the call controls, which spread with `justify`. */
  gap?: 4 | 10 | "none";
  /** `space-around` spreads the call controls across the width. Default `start`. */
  justify?: "start" | "space-around";
  /** `center` lines a row up on its middle (the composer). Default `stretch`. */
  align?: "stretch" | "center";
};

/**
 * The action area pinned under a phone screen, on a hairline. It never shares a screen with the tab bar. The padding
 * and the hairline are the same on every screen; the board footers differ only in direction, gap and spread.
 */
export function StickyFooter({ children, direction = "column", gap = 4, justify = "start", align = "stretch" }: StickyFooterProps) {
  return (
    <div className="ss-sticky-footer" data-direction={direction} data-gap={gap} data-justify={justify} data-align={align}>
      {children}
    </div>
  );
}
