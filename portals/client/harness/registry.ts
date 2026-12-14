// The client portal screen registry: one line per board a screen draws. Keys are `client/<Board>`
// (ui-refs/html/client/<Board>.html, ui-refs/fixtures/client/<Board>.json). Keep it sorted. Each line loads
// `../src/screens/<Name>.tsx` and takes `<Name>Screen` (harness.test.ts checks this), so Node can read this list
// without JSX. The browser harness (harness/main.tsx) and the pixel check (tests/visual/client-screens.spec.ts) walk it.
// A screen task adds ONE line here and nothing else in this file. One screen may serve several boards, each with its
// own fixture (a state per board).
import type { ScreenLoader } from "../../../tools/pixel/ss-harness.tsx";

// biome-ignore format: one line per screen, so two workers adding a screen rarely touch the same line
export const SCREENS: Record<string, ScreenLoader> = {
  "client/Account": () => import("../src/screens/Account.tsx").then((m) => m.AccountScreen),
  "client/AddConfirm": () => import("../src/screens/AddConfirm.tsx").then((m) => m.AddConfirmScreen),
  "client/AddOns": () => import("../src/screens/AddOns.tsx").then((m) => m.AddOnsScreen),
  "client/Billing": () => import("../src/screens/Billing.tsx").then((m) => m.BillingScreen),
  "client/Brand": () => import("../src/screens/Brand.tsx").then((m) => m.BrandScreen),
  "client/BrandPick": () => import("../src/screens/BrandPick.tsx").then((m) => m.BrandPickScreen),
  "client/Buy": () => import("../src/screens/Buy.tsx").then((m) => m.BuyScreen),
  "client/BuyDone": () => import("../src/screens/BuyDone.tsx").then((m) => m.BuyDoneScreen),
  "client/Cancel": () => import("../src/screens/Cancel.tsx").then((m) => m.CancelScreen),
  "client/Connect": () => import("../src/screens/Connect.tsx").then((m) => m.ConnectScreen),
  "client/Details": () => import("../src/screens/Details.tsx").then((m) => m.DetailsScreen),
  "client/FixPay": () => import("../src/screens/FixPay.tsx").then((m) => m.FixPayScreen),
  "client/Language": () => import("../src/screens/Language.tsx").then((m) => m.LanguageScreen),
  "client/Notices": () => import("../src/screens/Notices.tsx").then((m) => m.NoticesScreen),
  "client/People": () => import("../src/screens/People.tsx").then((m) => m.PeopleScreen),
  "client/Refer": () => import("../src/screens/Refer.tsx").then((m) => m.ReferScreen),
  "client/Terms": () => import("../src/screens/Terms.tsx").then((m) => m.TermsScreen),
};

/**
 * Only for a board whose screen is not the first `body > div`: the board element the screen draws, as a selector
 * (and `nth` when several match). Most screens need no entry.
 */
export const REF_SELECTORS: Record<string, { selector: string; nth?: number }> = {};
