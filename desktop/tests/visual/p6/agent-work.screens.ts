// Phase 6 screens: one agent's Work and History tabs and one job (P6-T47). One line per board, sorted.
import type { ScreenLoader } from "../../../src/ss/harness/screens.ts";

// biome-ignore format: one line per screen, so two workers adding a screen rarely touch the same line
export const SCREENS: Record<string, ScreenLoader> = {
  "admin/AgentHistory": () => import("../../../src/ss/agents/history/HistoryScreen.tsx").then((m) => m.HistoryScreen),
  "admin/AgentWork": () => import("../../../src/ss/agents/work/WorkScreen.tsx").then((m) => m.WorkScreen),
  "admin/Job": () => import("../../../src/ss/agents/job/JobScreen.tsx").then((m) => m.JobScreen),
};
