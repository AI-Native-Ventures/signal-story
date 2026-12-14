// The entrepreneur portal screen registry: one line per board a screen draws. Keys are `entrepreneur/<Board>`
// (ui-refs/html/entrepreneur/<Board>.html, ui-refs/fixtures/entrepreneur/<Board>.json). Keep it sorted. Each line loads
// `../src/screens/<Name>.tsx` and takes `<Name>Screen` (harness.test.ts checks this), so Node can read this list
// without JSX. The browser harness (harness/main.tsx) and the pixel check (tests/visual/entrepreneur-screens.spec.ts)
// walk it. A screen task adds ONE line here and nothing else in this file. One screen may serve several boards, each with
// its own fixture (a state per board).
import type { ScreenLoader } from "../../../tools/pixel/ss-harness.tsx";

// biome-ignore format: one line per screen, so two workers adding a screen rarely touch the same line
export const SCREENS: Record<string, ScreenLoader> = {
  "entrepreneur/Agreement": () => import("../src/screens/Agreement.tsx").then((m) => m.AgreementScreen),
  "entrepreneur/CallBacks": () => import("../src/screens/CallBacks.tsx").then((m) => m.CallBacksScreen),
  "entrepreneur/Calls": () => import("../src/screens/Calls.tsx").then((m) => m.CallsScreen),
  "entrepreneur/CallsEmpty": () => import("../src/screens/CallsEmpty.tsx").then((m) => m.CallsEmptyScreen),
  "entrepreneur/Done": () => import("../src/screens/Done.tsx").then((m) => m.DoneScreen),
  "entrepreneur/Lesson": () => import("../src/screens/Lesson.tsx").then((m) => m.LessonScreen),
  "entrepreneur/Lesson1": () => import("../src/screens/Lesson.tsx").then((m) => m.LessonScreen),
  "entrepreneur/Lesson2": () => import("../src/screens/Lesson.tsx").then((m) => m.LessonScreen),
  "entrepreneur/Paused": () => import("../src/screens/Paused.tsx").then((m) => m.PausedScreen),
  "entrepreneur/Practice": () => import("../src/screens/PracticeResult.tsx").then((m) => m.PracticeResultScreen),
  "entrepreneur/PracticeLive": () => import("../src/screens/PracticeLive.tsx").then((m) => m.PracticeLiveScreen),
  "entrepreneur/Quiz": () => import("../src/screens/Quiz.tsx").then((m) => m.QuizScreen),
  "entrepreneur/QuizFail": () => import("../src/screens/QuizFail.tsx").then((m) => m.QuizFailScreen),
  "entrepreneur/Tip": () => import("../src/screens/FirstVisitTips.tsx").then((m) => m.FirstVisitTipsScreen),
  "entrepreneur/Training": () => import("../src/screens/Training.tsx").then((m) => m.TrainingScreen),
  "entrepreneur/Trial": () => import("../src/screens/Trial.tsx").then((m) => m.TrialScreen),
};

/**
 * Only for a board whose screen is not the first `body > div`: the board element the screen draws, as a selector
 * (and `nth` when several match). Most screens need no entry.
 */
export const REF_SELECTORS: Record<
  string,
  { selector: string; nth?: number; shot?: string }
> = { "entrepreneur/Tip": { selector: "body > div", shot: "body" } };
