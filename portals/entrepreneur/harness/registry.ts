// The entrepreneur portal screen registry: one line per board a screen draws. Keys are `entrepreneur/<Board>`
// (ui-refs/html/entrepreneur/<Board>.html, ui-refs/fixtures/entrepreneur/<Board>.json). Keep it sorted. Each line loads
// `../src/screens/<Name>.tsx` and takes `<Name>Screen` (harness.test.ts checks this), so Node can read this list
// without JSX. The browser harness (harness/main.tsx) and the pixel check (tests/visual/entrepreneur-screens.spec.ts)
// walk it. A screen task adds ONE line here and nothing else in this file. One screen may serve several boards, each with
// its own fixture (a state per board).
import type { ScreenLoader } from "../../../tools/pixel/ss-harness.tsx";

// biome-ignore format: one line per screen, so two workers adding a screen rarely touch the same line
export const SCREENS: Record<string, ScreenLoader> = {
  "entrepreneur/Alerts": () => import("../src/screens/Alerts.tsx").then((m) => m.AlertsScreen),
  "entrepreneur/Applied": () => import("../src/screens/Applied.tsx").then((m) => m.AppliedScreen),
  "entrepreneur/ApplyForm": () => import("../src/screens/ApplyForm.tsx").then((m) => m.ApplyFormScreen),
  "entrepreneur/Code": () => import("../src/screens/ConfirmNumber.tsx").then((m) => m.ConfirmNumberScreen),
  "entrepreneur/Declined": () => import("../src/screens/Declined.tsx").then((m) => m.DeclinedScreen),
  "entrepreneur/Main": () => import("../src/screens/Apply.tsx").then((m) => m.ApplyScreen),
  "entrepreneur/SignCode": () => import("../src/screens/SignCode.tsx").then((m) => m.SignCodeScreen),
  "entrepreneur/SignIn": () => import("../src/screens/SignIn.tsx").then((m) => m.SignInScreen),
  "entrepreneur/Voice": () => import("../src/screens/Voice.tsx").then((m) => m.VoiceScreen),
  "entrepreneur/Waiting": () => import("../src/screens/Waiting.tsx").then((m) => m.WaitingScreen),
};

/**
 * Only for a board whose screen is not the first `body > div`: the board element the screen draws, as a selector
 * (and `nth` when several match). Most screens need no entry.
 */
export const REF_SELECTORS: Record<string, { selector: string; nth?: number }> = {};
