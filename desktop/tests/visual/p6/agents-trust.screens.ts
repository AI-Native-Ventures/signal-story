// Phase 6 screens: how much agents ask, and the tools grid (P6-T08). One line per board, sorted.
import type { ScreenLoader } from "../../../src/ss/harness/screens.ts";

// biome-ignore format: one line per screen, so two workers adding a screen rarely touch the same line
export const SCREENS: Record<string, ScreenLoader> = {
  "admin/AgentTools": () => import("../../../src/ss/agents/tools/ToolsScreen.tsx").then((m) => m.ToolsScreen),
  "admin/Autonomy": () => import("../../../src/ss/agents/trust/TrustScreen.tsx").then((m) => m.TrustScreen),
};
