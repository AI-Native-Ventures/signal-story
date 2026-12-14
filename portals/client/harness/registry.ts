// The client portal screen registry: one line per board a screen draws. Keys are `client/<Board>`
// (ui-refs/html/client/<Board>.html, ui-refs/fixtures/client/<Board>.json). Keep it sorted. Each line loads
// `../src/screens/<Name>.tsx` and takes `<Name>Screen` (harness.test.ts checks this), so Node can read this list
// without JSX. The browser harness (harness/main.tsx) and the pixel check (tests/visual/client-screens.spec.ts) walk it.
// A screen task adds ONE line here and nothing else in this file. One screen may serve several boards, each with its
// own fixture (a state per board).
import type { ScreenLoader } from "../../../tools/pixel/ss-harness.tsx";

// biome-ignore format: one line per screen, so two workers adding a screen rarely touch the same line
export const SCREENS: Record<string, ScreenLoader> = {
  "client/Building": () => import("../src/screens/Building.tsx").then((m) => m.BuildingScreen),
  "client/CallBack": () => import("../src/screens/CallBack.tsx").then((m) => m.CallBackScreen),
  "client/CallDone": () => import("../src/screens/CallDone.tsx").then((m) => m.CallDoneScreen),
  "client/ChatPerson": () => import("../src/screens/ChatPerson.tsx").then((m) => m.ChatPersonScreen),
  "client/Code": () => import("../src/screens/Code.tsx").then((m) => m.CodeScreen),
  "client/Invoice": () => import("../src/screens/Invoice.tsx").then((m) => m.InvoiceScreen),
  "client/Payments": () => import("../src/screens/Payments.tsx").then((m) => m.PaymentsScreen),
  "client/SignIn": () => import("../src/screens/SignIn.tsx").then((m) => m.SignInScreen),
  "client/Start": () => import("../src/screens/Start.tsx").then((m) => m.StartScreen),
  "client/StartUsed": () => import("../src/screens/StartUsed.tsx").then((m) => m.StartUsedScreen),
  "client/Terms": () => import("../src/screens/Terms.tsx").then((m) => m.TermsScreen),
  "client/Verify": () => import("../src/screens/Verify.tsx").then((m) => m.VerifyScreen),
  "client/VerifyWrong": () => import("../src/screens/VerifyWrong.tsx").then((m) => m.VerifyWrongScreen),
};

/**
 * Only for a board whose screen is not the first `body > div`: the board element the screen draws, as a selector
 * (and `nth` when several match). Most screens need no entry.
 */
export const REF_SELECTORS: Record<string, { selector: string; nth?: number }> = {};
