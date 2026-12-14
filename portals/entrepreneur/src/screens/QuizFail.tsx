import { t } from "@signal-story/i18n";
import {
  Badge,
  Button,
  HairlineRow,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import type { QuizFailVm } from "./QuizFail.vm.ts";

const TITLE_BLOCK: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  alignItems: "flex-start",
  gap: "var(--ss-space-10)",
};
const LEDE: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-lede-size)",
  lineHeight: "var(--ss-type-phone-lede-line-height)",
  color: "var(--ss-color-muted)",
};
const REVIEW: CSSProperties = { display: "flex", flexDirection: "column" };
const QUESTION: CSSProperties = {
  fontSize: "var(--ss-type-phone-name-size)",
  fontWeight: "var(--ss-type-phone-name-weight)",
};
const ANSWER: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  color: "var(--ss-color-muted)",
};

export type QuizFailScreenProps = {
  vm: QuizFailVm;
  /** "Try again", "Read the lessons again" or the back arrow was pressed. The router passes its own navigation here. */
  onOpen?: (href: string, event: MouseEvent<HTMLElement>) => void;
};

/** entrepreneur/QuizFail: one answer short, what to look at, and a way to try again. */
export function QuizFailScreen({ vm, onOpen }: QuizFailScreenProps) {
  const missing = vm.needed - vm.score;
  return (
    <PhoneShell
      topBar={
        <PhoneTopBar
          backHref={vm.backHref}
          onBack={(event) => onOpen?.(vm.backHref, event)}
          meta={vm.name}
        />
      }
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            href={vm.tryAgainHref}
            onClick={(event) => onOpen?.(vm.tryAgainHref, event)}
          >
            {t("entrepreneur.quiz-fail.tryAgain")}
          </Button>
          <Button
            size="phone-text"
            variant="ghost"
            href={vm.lessonsHref}
            onClick={(event) => onOpen?.(vm.lessonsHref, event)}
          >
            {t("entrepreneur.quiz-fail.lessons")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={TITLE_BLOCK}>
        <Badge tone="attention">
          {t("entrepreneur.quiz-fail.score", {
            score: vm.score,
            total: vm.total,
          })}
        </Badge>
        <PageTitle surface="phone">
          {missing === 1
            ? t("entrepreneur.quiz-fail.oneMore")
            : t("entrepreneur.quiz-fail.moreToPass", { count: missing })}
        </PageTitle>
        <p style={LEDE}>
          {t("entrepreneur.quiz-fail.need", { needed: vm.needed })}
        </p>
      </div>
      <div style={REVIEW}>
        {vm.review.map((item) => (
          <HairlineRow key={item.question} surface="phone" direction="column">
            <span style={QUESTION}>{item.question}</span>
            <span style={ANSWER}>{item.answer}</span>
          </HairlineRow>
        ))}
      </div>
    </PhoneShell>
  );
}
