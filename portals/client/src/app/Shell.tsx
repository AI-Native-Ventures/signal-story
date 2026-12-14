import { Outlet } from "@tanstack/react-router";

/**
 * The frame every client portal route draws inside: one phone column, 390 wide at most, centred, light only. A screen
 * brings its own top bar and footer (PhoneShell), so the frame adds nothing but the width.
 */
export function Shell() {
  return (
    <div
      style={{
        maxWidth: "var(--ss-layout-phone-board-width)",
        margin: "0 auto",
        minHeight: "100dvh",
        background: "var(--ss-color-surface)",
        color: "var(--ss-color-ink)",
      }}
    >
      <Outlet />
    </div>
  );
}
