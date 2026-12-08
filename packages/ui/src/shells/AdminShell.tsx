import type { ReactNode } from "react";

export type AdminShellProps = {
  /** The rail, normally `<AdminNav />`. */
  nav: ReactNode;
  /** The page. It sits in the `main` landmark: padding 28 32 40, blocks 20 apart. */
  children: ReactNode;
};

/**
 * The admin page frame: the nav (232) beside the main area on the page colour. The main area wraps under the nav when
 * there is less than 560 left, as the boards' own flex rule does.
 */
export function AdminShell({ nav, children }: AdminShellProps) {
  return (
    <div className="ss-admin-shell">
      {nav}
      <main className="ss-admin-shell__main">{children}</main>
    </div>
  );
}
