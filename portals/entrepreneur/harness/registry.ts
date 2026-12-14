// The entrepreneur portal screen registry: one line per board a screen draws. Keys are `entrepreneur/<Board>`
// (ui-refs/html/entrepreneur/<Board>.html, ui-refs/fixtures/entrepreneur/<Board>.json). Keep it sorted. Each line loads
// `../src/screens/<Name>.tsx` and takes `<Name>Screen` (harness.test.ts checks this), so Node can read this list
// without JSX. The browser harness (harness/main.tsx) and the pixel check (tests/visual/entrepreneur-screens.spec.ts)
// walk it. A screen task adds ONE line here and nothing else in this file. One screen may serve several boards, each with
// its own fixture (a state per board).
import type { ScreenLoader } from "../../../tools/pixel/ss-harness.tsx";

// biome-ignore format: one line per screen, so two workers adding a screen rarely touch the same line
export const SCREENS: Record<string, ScreenLoader> = {
  "entrepreneur/AddBiz": () => import("../src/screens/AddBiz.tsx").then((m) => m.AddBizScreen),
  "entrepreneur/Break": () => import("../src/screens/Break.tsx").then((m) => m.BreakScreen),
  "entrepreneur/CareList": () => import("../src/screens/CareList.tsx").then((m) => m.CareListScreen),
  "entrepreneur/ChangeNumber": () => import("../src/screens/ChangeNumber.tsx").then((m) => m.ChangeNumberScreen),
  "entrepreneur/ClientCare": () => import("../src/screens/ClientCare.tsx").then((m) => m.ClientCareScreen),
  "entrepreneur/ClientView": () => import("../src/screens/ClientView.tsx").then((m) => m.ClientViewScreen),
  "entrepreneur/Clients": () => import("../src/screens/Clients.tsx").then((m) => m.ClientsScreen),
  "entrepreneur/ClientsEmpty": () => import("../src/screens/Clients.tsx").then((m) => m.ClientsScreen),
  "entrepreneur/Earn": () => import("../src/screens/Earn.tsx").then((m) => m.EarnScreen),
  "entrepreneur/EarnEmpty": () => import("../src/screens/Earn.tsx").then((m) => m.EarnScreen),
  "entrepreneur/Guide": () => import("../src/screens/Guide.tsx").then((m) => m.GuideScreen),
  "entrepreneur/GuideTopic": () => import("../src/screens/GuideTopic.tsx").then((m) => m.GuideTopicScreen),
  "entrepreneur/Hours": () => import("../src/screens/Hours.tsx").then((m) => m.HoursScreen),
  "entrepreneur/Language": () => import("../src/screens/Language.tsx").then((m) => m.LanguageScreen),
  "entrepreneur/Leave": () => import("../src/screens/Leave.tsx").then((m) => m.LeaveScreen),
  "entrepreneur/Me": () => import("../src/screens/Me.tsx").then((m) => m.MeScreen),
  "entrepreneur/MyLink": () => import("../src/screens/MyLink.tsx").then((m) => m.MyLinkScreen),
  "entrepreneur/MyPhoto": () => import("../src/screens/MyPhoto.tsx").then((m) => m.MyPhotoScreen),
  "entrepreneur/OfferMore": () => import("../src/screens/OfferMore.tsx").then((m) => m.OfferMoreScreen),
  "entrepreneur/Payout": () => import("../src/screens/Payout.tsx").then((m) => m.PayoutScreen),
  "entrepreneur/Query": () => import("../src/screens/Query.tsx").then((m) => m.QueryScreen),
  "entrepreneur/QuerySent": () => import("../src/screens/QuerySent.tsx").then((m) => m.QuerySentScreen),
  "entrepreneur/Statements": () => import("../src/screens/Statements.tsx").then((m) => m.StatementsScreen),
};

/**
 * Only for a board whose screen is not the first `body > div`: the board element the screen draws, as a selector
 * (and `nth` when several match). Most screens need no entry.
 */
export const REF_SELECTORS: Record<string, { selector: string; nth?: number }> =
  {};
