// Phase 6 screens: Settings, Rules and timers (P6-T49). One line per board, sorted.
import type { ScreenLoader } from "../../../src/ss/harness/screens.ts";

// biome-ignore format: one line per screen, so two workers adding a screen rarely touch the same line
export const SCREENS: Record<string, ScreenLoader> = {
  "admin/SettingsRules": () => import("../../../src/ss/settings/rules/RulesTimersScreen.tsx").then((m) => m.RulesTimersScreen),
};
