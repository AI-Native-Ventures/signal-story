import { t } from "@signal-story/i18n";

/**
 * The Training screen's view model: the five steps of joining in the order the portal draws them, how many are done, and
 * where "Carry on" goes. `trainingVm` builds it from GET /api/ss/team/training.
 */
export type TrainingStepState = "done" | "current" | "todo";

export type TrainingStepVm = {
  /** `sell`, `earn`, `call`, `quiz` or `practice`. */
  slug: string;
  title: string;
  /** The grey line under the title: "3 minutes", "8 questions", "An agent plays the owner". */
  detail: string;
  state: TrainingStepState;
  /** Where the step opens. Only a done step and the current one open; a step still to come is not a link. */
  href: string | null;
};

export type TrainingVm = {
  /** The person's name as shown in the top bar. */
  name: string;
  steps: TrainingStepVm[];
  /** Steps finished. The header reads "{done} of {total}". */
  done: number;
  total: number;
  /** Where "Carry on" goes: the current step, or the working app when every step is done. */
  carryOnHref: string;
};

/** The order the portal draws the steps in. The admin board lists them differently; the portal boards win. */
export const TRAINING_ORDER = [
  "sell",
  "earn",
  "call",
  "quiz",
  "practice",
] as const;

/** One step as GET /api/ss/team/training sends it. */
export type TrainingStepResponse = {
  slug: string;
  title: string;
  /** Reading time of a lesson. */
  minutes?: number | null;
  /** The number of questions of the quiz. */
  questions?: number | null;
  done: boolean;
};

export type TrainingResponse = { name: string; steps: TrainingStepResponse[] };

/** `/training/<slug>` for a lesson, `/training/quiz` and `/training/practice` for the last two. */
export const trainingHref = (slug: string) => `/training/${slug}`;

function detailOf(step: TrainingStepResponse): string {
  if (step.slug === "quiz") {
    const count = step.questions ?? 0;
    return count === 1
      ? t("entrepreneur.training.questionOne", { count })
      : t("entrepreneur.training.questionOther", { count });
  }
  if (step.slug === "practice")
    return t("entrepreneur.training.practiceDetail");
  const count = step.minutes ?? 0;
  return count === 1
    ? t("entrepreneur.training.minuteOne", { count })
    : t("entrepreneur.training.minuteOther", { count });
}

/**
 * The server's answer as the screen shows it: the steps in portal order (a step the portal does not know is left out),
 * the first step not done is the current one, the rest are still to come.
 */
export function trainingVm(response: TrainingResponse): TrainingVm {
  const known = TRAINING_ORDER.map((slug) =>
    response.steps.find((step) => step.slug === slug),
  ).filter((step): step is TrainingStepResponse => step !== undefined);
  const firstOpen = known.findIndex((step) => !step.done);
  const steps = known.map((step, index): TrainingStepVm => {
    const state: TrainingStepState = step.done
      ? "done"
      : index === firstOpen
        ? "current"
        : "todo";
    return {
      slug: step.slug,
      title: step.title,
      detail: detailOf(step),
      state,
      href: state === "todo" ? null : trainingHref(step.slug),
    };
  });
  const current = steps.find((step) => step.state === "current");
  return {
    name: response.name,
    steps,
    done: steps.filter((step) => step.state === "done").length,
    total: steps.length,
    carryOnHref: current?.href ?? "/calls",
  };
}
