// Phase 6 screens: Browser sites and rules (P6-T11). One line per board, sorted by key.
import type { ScreenLoader } from "../../../src/ss/harness/screens.ts";

// biome-ignore format: one line per screen, so two workers adding a screen rarely touch the same line
export const SCREENS: Record<string, ScreenLoader> = {
  "admin/BrowserRules": () => import("../../../src/ss/browser/rules/RulesScreen.tsx").then((m) => m.RulesScreen),
  "admin/BrowserSites": () => import("../../../src/ss/browser/sites/SitesScreen.tsx").then((m) => m.SitesScreen),
};
