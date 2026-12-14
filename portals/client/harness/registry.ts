// The client portal screen registry: one line per board a screen draws. Keys are `client/<Board>`
// (ui-refs/html/client/<Board>.html, ui-refs/fixtures/client/<Board>.json). Keep it sorted. Each line loads
// `../src/screens/<Name>.tsx` and takes `<Name>Screen` (harness.test.ts checks this), so Node can read this list
// without JSX. The browser harness (harness/main.tsx) and the pixel check (tests/visual/client-screens.spec.ts) walk it.
// A screen task adds ONE line here and nothing else in this file. One screen may serve several boards, each with its
// own fixture (a state per board).
import type { ScreenLoader } from "../../../tools/pixel/ss-harness.tsx";

// biome-ignore format: one line per screen, so two workers adding a screen rarely touch the same line
export const SCREENS: Record<string, ScreenLoader> = {
  "client/AllWeeks": () => import("../src/screens/AllWeeks.tsx").then((m) => m.AllWeeksScreen),
  "client/Approve": () => import("../src/screens/Approve.tsx").then((m) => m.ApproveScreen),
  "client/Change": () => import("../src/screens/Change.tsx").then((m) => m.ChangeScreen),
  "client/Home": () => import("../src/screens/Home.tsx").then((m) => m.HomeScreen),
  "client/HomeFailed": () => import("../src/screens/Home.tsx").then((m) => m.HomeScreen),
  "client/HomePaused": () => import("../src/screens/Home.tsx").then((m) => m.HomeScreen),
  "client/LastWeek": () => import("../src/screens/WeekPosts.tsx").then((m) => m.WeekPostsScreen),
  "client/Months": () => import("../src/screens/Months.tsx").then((m) => m.MonthsScreen),
  "client/Photos": () => import("../src/screens/Photos.tsx").then((m) => m.PhotosScreen),
  "client/PostSettings": () => import("../src/screens/PostSettings.tsx").then((m) => m.PostSettingsScreen),
  "client/Terms": () => import("../src/screens/Terms.tsx").then((m) => m.TermsScreen),
  "client/WeekPosts": () => import("../src/screens/WeekPosts.tsx").then((m) => m.WeekPostsScreen),
};

/**
 * Only for a board whose screen is not the first `body > div`: the board element the screen draws, as a selector
 * (and `nth` when several match). Most screens need no entry.
 */
export const REF_SELECTORS: Record<string, { selector: string; nth?: number }> = {};
