// Phase 6 screens: Settings, Rules and timers wired to the relay (P6-T58). One line per board, sorted.
// This registration replaces the pure screen's (settings-rules.screens.ts): the board is checked against the real route
// over a fake relay (RulesTimersWiredScreen), so mountSections, the loading state and toVm are in the shot.
import type { ScreenLoader } from "../../../src/ss/harness/screens.ts";

// biome-ignore format: one line per screen, so two workers adding a screen rarely touch the same line
export const SCREENS: Record<string, ScreenLoader> = {
  "admin/SettingsRules": () => import("../../../src/ss/settings/rules/RulesTimersWiredScreen.tsx").then((m) => m.RulesTimersWiredScreen),
};
