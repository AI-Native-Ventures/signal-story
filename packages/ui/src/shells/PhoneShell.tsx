import type { ReactNode } from "react";

/** The gaps between blocks in the body that the boards use (design tokens `--ss-space-*`). */
export type PhoneBodyGap = 8 | 10 | 12 | 14 | 16 | 18 | 20 | 24 | 28;

export type PhoneShellProps = {
  /** Normally `<PhoneTopBar />`. */
  topBar: ReactNode;
  /** A `<StickyFooter>`. Not with a tab bar. */
  footer?: ReactNode;
  /** A `<TabBar>`. Not with a footer. */
  tabBar?: ReactNode;
  /** Space between the blocks of the body. The boards set it per screen. Default 16. */
  bodyGap?: PhoneBodyGap;
  /** The screen. It sits in the `main` landmark: padding 20 20 0, clipped at the shell's edge. */
  children: ReactNode;
};

/** The phone frame, 390 x 844: top bar, body that fills the rest, then footer or tab bar pinned at the bottom. */
export function PhoneShell({ topBar, footer, tabBar, bodyGap = 16, children }: PhoneShellProps) {
  return (
    <div className="ss-phone-shell">
      {topBar}
      <main className="ss-phone-shell__body" style={{ gap: `var(--ss-space-${bodyGap})` }}>
        {children}
      </main>
      {footer}
      {tabBar}
    </div>
  );
}
