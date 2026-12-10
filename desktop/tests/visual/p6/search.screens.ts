// Phase 6 screens: global Search results (P6-T50). One line per board, sorted.
import type { ScreenLoader } from "../../../src/ss/harness/screens.ts";

// biome-ignore format: one line per screen, so two workers adding a screen rarely touch the same line
export const SCREENS: Record<string, ScreenLoader> = {
  "admin/Search": () => import("../../../src/ss/search/SearchScreen.tsx").then((m) => m.SearchScreen),
};
