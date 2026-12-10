// Phase 6 screens: one agent's Instructions and limits tab (P6-T46). One line per board, sorted.
import type { ScreenLoader } from "../../../src/ss/harness/screens.ts";

// biome-ignore format: one line per screen, so two workers adding a screen rarely touch the same line
export const SCREENS: Record<string, ScreenLoader> = {
  "admin/AgentRules": () => import("../../../src/ss/agents/rules/RulesScreen.tsx").then((m) => m.RulesScreen),
};
