import type { ReactNode } from "react";

export type AdminScrimShellProps = {
  /** The rail, normally `<AdminNav />`. */
  nav: ReactNode;
  /** Height in px the page is at least, as the board draws it. */
  minHeight: number;
  /** What sits on the scrim, normally a modal surface. */
  children: ReactNode;
};

/**
 * An admin page behind a dialog: the nav (232) beside a main area that is the solid admin scrim, with its content at the
 * top and centred. The shell's own main area is the page colour, so a page that shows only a dialog uses this instead.
 */
export function AdminScrimShell({
  nav,
  minHeight,
  children,
}: AdminScrimShellProps) {
  return (
    <div className="ss-admin-scrim-shell" style={{ minHeight }}>
      {nav}
      <main className="ss-admin-scrim-shell__main">{children}</main>
    </div>
  );
}
