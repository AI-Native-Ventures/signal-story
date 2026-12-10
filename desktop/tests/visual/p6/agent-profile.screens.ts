// Phase 6 screens: one agent's Profile tab (P6-T45). One line per board, sorted.
import type { ScreenLoader } from "../../../src/ss/harness/screens.ts";

// biome-ignore format: one line per screen, so two workers adding a screen rarely touch the same line
export const SCREENS: Record<string, ScreenLoader> = {
  "admin/Agent": () => import("../../../src/ss/agents/profile/ProfileScreen.tsx").then((m) => m.ProfileScreen),
};
