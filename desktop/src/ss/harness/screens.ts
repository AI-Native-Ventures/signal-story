// The screen registry: one line per board a screen draws. Keys are `<surface>/<Board>` (ui-refs/html/<key>.html,
// ui-refs/fixtures/<key>.json). Keep it sorted. Each line loads `screens/<Name>.tsx` and takes `<Name>Screen`
// (screens.test.mjs checks this), so the file never imports a component and Node can read this list without JSX.
// The browser harness (main.tsx), the pixel check (tests/visual/ss-screens.browser.spec.ts) and the Electron harness
// (Task 10) all walk this list. One screen may serve several boards, each with its own fixture (a state per board).
import type { ComponentType } from "react";

/** Loads a screen component. `vm: never` lets every screen's own VM type fit in one list; the harness casts the fixture. */
export type ScreenLoader = () => Promise<ComponentType<{ vm: never }>>;

// biome-ignore format: one line per screen, so two workers adding a screen rarely touch the same line
export const SCREENS: Record<string, ScreenLoader> = {
  "admin/AddLead": () => import("../screens/AddLead.tsx").then((m) => m.AddLeadScreen),
  "admin/AgentsControlBanner": () => import("../screens/TestMode.tsx").then((m) => m.TestModeScreen),
  "admin/AgentsControlTestMode": () => import("../screens/TestMode.tsx").then((m) => m.TestModeScreen),
  "admin/Campaign": () => import("../screens/Campaign.tsx").then((m) => m.CampaignScreen),
  "admin/Industry": () => import("../screens/DiscoveryIndustry.tsx").then((m) => m.DiscoveryIndustryScreen),
  "admin/Leads": () => import("../screens/DiscoveryHome.tsx").then((m) => m.DiscoveryHomeScreen),
  "admin/LeadsList": () => import("../screens/LeadsList.tsx").then((m) => m.LeadsListScreen),
  "admin/Outreach": () => import("../screens/Outreach.tsx").then((m) => m.OutreachScreen),
  "admin/Pipeline": () => import("../screens/Pipeline.tsx").then((m) => m.PipelineScreen),
  "admin/SignIn": () => import("../screens/SignIn.tsx").then((m) => m.SignInScreen),
  "admin/SignInExpired": () => import("../screens/SignIn.tsx").then((m) => m.SignInScreen),
  "admin/SignInSent": () => import("../screens/SignIn.tsx").then((m) => m.SignInScreen),
  "admin/TypeDetails": () => import("../screens/TypeDetails.tsx").then((m) => m.TypeDetailsScreen),
};

/**
 * Only for a board whose screen is not the first `body > div`: the board element the screen draws, as a selector
 * (and `nth` when several match). Most screens need no entry.
 * A screen that draws only a PART of a board (a crop) has its own registry key and says which board it crops:
 * `board` is the board file name in the same surface folder (default: the key's own name), `selector` the board
 * element, and `shot` the element of the rendered screen to compare it with (default: the whole screen), so the
 * screen may also draw other parts that the crop leaves out.
 */
export const REF_SELECTORS: Record<
  string,
  { selector: string; nth?: number; board?: string; shot?: string }
> = {
  "admin/AgentsControlBanner": {
    board: "AgentsControl",
    selector: "main > div:first-child a",
    shot: '[data-crop="banner"]',
  },
  "admin/AgentsControlTestMode": {
    board: "AgentsControl",
    selector: 'section:has(h2:text-is("Test mode"))',
    shot: '[data-crop="testMode"]',
  },
};
