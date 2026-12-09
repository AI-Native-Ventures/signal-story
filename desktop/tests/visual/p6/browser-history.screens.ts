// Phase 6 screens: Browser hand-over, history and agent stopped (P6-T10). One line per board, sorted by key.
import type { ScreenLoader } from "../../../src/ss/harness/screens.ts";

// biome-ignore format: one line per screen, so two workers adding a screen rarely touch the same line
export const SCREENS: Record<string, ScreenLoader> = {
  "admin/AgentProblem": () => import("../../../src/ss/agents/problem/ProblemScreen.tsx").then((m) => m.ProblemScreen),
  "admin/BrowserHandoff": () => import("../../../src/ss/browser/handoff/HandoffScreen.tsx").then((m) => m.HandoffScreen),
  "admin/BrowserRun": () => import("../../../src/ss/browser/history/HistoryScreen.tsx").then((m) => m.HistoryScreen),
};
