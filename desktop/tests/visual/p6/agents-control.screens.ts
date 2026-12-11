// Phase 6 screens: Agents, budgets and schedules (P6-T07). One line per board, sorted.
import type { ScreenLoader } from "../../../src/ss/harness/screens.ts";

// biome-ignore format: one line per screen, so two workers adding a screen rarely touch the same line
export const SCREENS: Record<string, ScreenLoader> = {
  "admin/AgentsControl": () => import("../../../src/ss/agents/control/ControlScreen.tsx").then((m) => m.ControlScreen),
};
