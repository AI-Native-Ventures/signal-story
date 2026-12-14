/**
 * The Quiz screen's view model: the questions (GET /api/ss/team/quiz, which carries no answer key), where she is and what
 * she has picked so far. The screen walks the questions itself and, on "Check" of the last one, hands all the answers over
 * once (`onSubmit`); the server marks them (POST /api/ss/team/quiz { answers }) and the result page is the next screen.
 */
export type QuizOption = { id: string; text: string };

export type QuizQuestion = { id: string; text: string; options: QuizOption[] };

export type QuizVm = {
  questions: QuizQuestion[];
  /** The question on screen, counting from 0. A new quiz (and "Try again") starts at 0. */
  index: number;
  /** What she has picked so far: question id to option id. */
  picked: Record<string, string>;
  /** The answers are on their way to the server: "Check" shows the ring and ignores taps. */
  submitting?: boolean;
  /** The back arrow of the first question: the training list. */
  backHref: string;
};

/** One answer as posted: the question and the option she picked. */
export type QuizAnswer = { questionId: string; optionId: string };

/** The answers in question order, or null while a question has no pick (a quiz is only handed over complete). */
export function quizAnswers(
  questions: readonly QuizQuestion[],
  picked: Readonly<Record<string, string>>,
): QuizAnswer[] | null {
  const answers: QuizAnswer[] = [];
  for (const question of questions) {
    const optionId = picked[question.id];
    if (
      optionId === undefined ||
      !question.options.some((option) => option.id === optionId)
    )
      return null;
    answers.push({ questionId: question.id, optionId });
  }
  return answers;
}

/** The first question, nothing picked. */
export function newQuiz(
  questions: QuizQuestion[],
  backHref = "/training",
): QuizVm {
  return { questions, index: 0, picked: {}, backHref };
}
