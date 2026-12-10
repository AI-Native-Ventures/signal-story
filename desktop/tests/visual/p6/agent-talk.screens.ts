// Phase 6 screens: talk to one agent (P6-T48). One line per board, sorted.
import type { ScreenLoader } from "../../../src/ss/harness/screens.ts";

// biome-ignore format: one line per screen, so two workers adding a screen rarely touch the same line
export const SCREENS: Record<string, ScreenLoader> = {
  "admin/AgentChat": () => import("../../../src/ss/agents/talk/TalkScreen.tsx").then((m) => m.TalkScreen),
};
