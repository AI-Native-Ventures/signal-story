/**
 * The "Quiz: not passed" screen's view model: the score, how many right answers she needs, and the questions she got wrong
 * with the right answers (POST /api/ss/team/quiz answers `passed: false` with the wrong topics and answers).
 */
export type QuizReviewItem = { question: string; answer: string };

export type QuizFailVm = {
  /** The person's name as shown in the top bar. */
  name: string;
  score: number;
  total: number;
  /** Right answers needed to pass. */
  needed: number;
  review: QuizReviewItem[];
  /** "Try again": the quiz from question 1. */
  tryAgainHref: string;
  /** "Read the lessons again": the training list. */
  lessonsHref: string;
  /** The back arrow: the training list. */
  backHref: string;
};

/** What the quiz answers when she did not pass. */
export type QuizFailResponse = {
  score: number;
  total: number;
  needed: number;
  wrong: QuizReviewItem[];
};

export function quizFailVm(
  name: string,
  response: QuizFailResponse,
): QuizFailVm {
  return {
    name,
    score: response.score,
    total: response.total,
    needed: response.needed,
    review: response.wrong.map(({ question, answer }) => ({
      question,
      answer,
    })),
    tryAgainHref: "/training/quiz",
    lessonsHref: "/training",
    backHref: "/training",
  };
}
