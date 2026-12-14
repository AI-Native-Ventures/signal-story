// The entrepreneur portal screen registry: one line per board a screen draws. Keys are `entrepreneur/<Board>`
// (ui-refs/html/entrepreneur/<Board>.html, ui-refs/fixtures/entrepreneur/<Board>.json). Keep it sorted. Each line loads
// `../src/screens/<Name>.tsx` and takes `<Name>Screen` (harness.test.ts checks this), so Node can read this list
// without JSX. The browser harness (harness/main.tsx) and the pixel check (tests/visual/entrepreneur-screens.spec.ts)
// walk it. A screen task adds ONE line here and nothing else in this file. One screen may serve several boards, each with
// its own fixture (a state per board).
import type { ScreenLoader } from "../../../tools/pixel/ss-harness.tsx";

// biome-ignore format: one line per screen, so two workers adding a screen rarely touch the same line
export const SCREENS: Record<string, ScreenLoader> = {
  "entrepreneur/Brief": () => import("../src/screens/Brief.tsx").then((m) => m.BriefScreen),
  "entrepreneur/BriefMore": () => import("../src/screens/BriefMore.tsx").then((m) => m.BriefMoreScreen),
  "entrepreneur/CallBackPick": () => import("../src/screens/CallBackPick.tsx").then((m) => m.CallBackPickScreen),
  "entrepreneur/ChatClient": () => import("../src/screens/ChatClient.tsx").then((m) => m.ChatClientScreen),
  "entrepreneur/ChatLead": () => import("../src/screens/ChatLead.tsx").then((m) => m.ChatLeadScreen),
  "entrepreneur/HelpSheet": () => import("../src/screens/HelpSheet.tsx").then((m) => m.HelpSheetScreen),
  "entrepreneur/Result": () => import("../src/screens/Result.tsx").then((m) => m.ResultScreen),
  "entrepreneur/SentLink": () => import("../src/screens/SentLink.tsx").then((m) => m.SentLinkScreen),
  "entrepreneur/TrialFeedback": () => import("../src/screens/TrialFeedback.tsx").then((m) => m.TrialFeedbackScreen),
  "entrepreneur/Won": () => import("../src/screens/Won.tsx").then((m) => m.WonScreen),
};

/**
 * Only for a board whose screen is not the first `body > div`: the board element the screen draws, as a selector
 * (and `nth` when several match). Most screens need no entry.
 */
export const REF_SELECTORS: Record<string, { selector: string; nth?: number }> =
  {};
