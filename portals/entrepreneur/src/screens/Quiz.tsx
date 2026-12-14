import { t } from "@signal-story/i18n";
import {
  Button,
  ChoiceCard,
  ChoiceCardText,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
} from "@signal-story/ui";
import { type CSSProperties, type MouseEvent, useRef, useState } from "react";
import { type QuizAnswer, type QuizVm, quizAnswers } from "./Quiz.vm.ts";

const TITLE_BLOCK: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
};
const EYEBROW: CSSProperties = {
  fontSize: "var(--ss-type-badge-size)",
  lineHeight: "var(--ss-type-badge-line-height)",
  fontWeight: "var(--ss-type-badge-weight)",
  color: "var(--ss-color-muted)",
  textTransform: "uppercase",
};
const OPTIONS: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-10)",
};

export type QuizScreenProps = {
  vm: QuizVm;
  /** "Check" on the last question: all the answers, in question order, once. */
  onSubmit?: (answers: QuizAnswer[]) => void;
  /** The back arrow on the first question. Later questions step back one question instead. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
};

/** What the screen needs to know the view model by: it starts over when the app hands over a different quiz or place. */
const keyOf = (vm: QuizVm) =>
  JSON.stringify([
    vm.index,
    vm.picked,
    vm.questions.map((q) => q.id),
    vm.submitting === true,
  ]);

/**
 * entrepreneur/Quiz: one question and its answers. "Check" waits for a pick, moves to the next question, and on the last
 * one hands every answer over once. The screen keeps the picks itself, starting from the view model.
 */
export function QuizScreen({ vm, onSubmit, onBack }: QuizScreenProps) {
  const [index, setIndex] = useState(vm.index);
  const [picked, setPicked] = useState(vm.picked);
  const [seen, setSeen] = useState(() => keyOf(vm));
  // Taps that come before the app has shown the ring (`vm.submitting`) must still post only once.
  const sent = useRef(false);
  const key = keyOf(vm);
  if (seen !== key) {
    setSeen(key);
    setIndex(vm.index);
    setPicked(vm.picked);
    sent.current = false;
  }

  const total = vm.questions.length;
  const question = vm.questions[Math.min(index, total - 1)];
  if (question === undefined) return null;
  const last = index >= total - 1;
  const choice = picked[question.id];

  const check = () => {
    if (choice === undefined || vm.submitting === true) return;
    if (!last) {
      setIndex(index + 1);
      return;
    }
    const answers = quizAnswers(vm.questions, picked);
    if (answers === null) return;
    if (sent.current) return;
    sent.current = true;
    onSubmit?.(answers);
  };

  const back = (event: MouseEvent<HTMLElement>) => {
    if (index > 0) {
      event.preventDefault();
      setIndex(index - 1);
      return;
    }
    onBack?.(event);
  };

  return (
    <PhoneShell
      topBar={
        <PhoneTopBar
          backHref={vm.backHref}
          onBack={back}
          meta={t("entrepreneur.quiz.position", { n: index + 1, total })}
        />
      }
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            disabled={choice === undefined}
            loading={vm.submitting === true}
            onClick={check}
          >
            {t("entrepreneur.quiz.check")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={TITLE_BLOCK}>
        <span style={EYEBROW}>
          {t("entrepreneur.quiz.question", { n: index + 1 })}
        </span>
        <PageTitle surface="phone">{question.text}</PageTitle>
      </div>
      <div style={OPTIONS}>
        {question.options.map((option) => (
          <ChoiceCard
            key={option.id}
            selected={choice === option.id}
            onChange={() => setPicked({ ...picked, [question.id]: option.id })}
          >
            <ChoiceCardText title={option.text} />
          </ChoiceCard>
        ))}
      </div>
    </PhoneShell>
  );
}
