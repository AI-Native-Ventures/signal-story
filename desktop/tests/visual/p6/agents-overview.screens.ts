// Phase 6 screens: the Agents overview (P6-T12). One line per board, sorted.
import type { ScreenLoader } from "../../../src/ss/harness/screens.ts";

// biome-ignore format: one line per screen, so two workers adding a screen rarely touch the same line
export const SCREENS: Record<string, ScreenLoader> = {
  "admin/Agents": () => import("../../../src/ss/agents/overview/OverviewScreen.tsx").then((m) => m.OverviewScreen),
};
