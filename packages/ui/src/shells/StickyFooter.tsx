import type { ReactNode } from "react";

export type StickyFooterProps = {
  /** The screen's actions, stacked 4 apart: a primary button, then perhaps a text button. */
  children: ReactNode;
};

/** The action area pinned under a phone screen, on a hairline. It never shares a screen with the tab bar. */
export function StickyFooter({ children }: StickyFooterProps) {
  return <div className="ss-sticky-footer">{children}</div>;
}
