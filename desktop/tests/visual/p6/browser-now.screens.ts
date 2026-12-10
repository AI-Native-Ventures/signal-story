// Phase 6 screens: Browser now and approvals (P6-T09). One line per board, sorted by key.
import type { ScreenLoader } from "../../../src/ss/harness/screens.ts";

// biome-ignore format: one line per screen, so two workers adding a screen rarely touch the same line
export const SCREENS: Record<string, ScreenLoader> = {
  "admin/Browser": () => import("../../../src/ss/browser/now/NowScreen.tsx").then((m) => m.NowScreen),
  "admin/BrowserApprovals": () => import("../../../src/ss/browser/approvals/ApprovalsScreen.tsx").then((m) => m.ApprovalsScreen),
};
