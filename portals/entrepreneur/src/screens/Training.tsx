import { t } from "@signal-story/i18n";
import {
  Button,
  Icon,
  isPlainLeftClick,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  ProgressBar,
  StepMarker,
  StickyFooter,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import type { TrainingStepVm, TrainingVm } from "./Training.vm.ts";

const HEAD: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-14)",
};
const PROGRESS_ROW: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-12)",
};
const PROGRESS_BAR: CSSProperties = { flex: 1 };
const COUNT: CSSProperties = {
  fontSize: "var(--ss-type-card-title-size)",
  lineHeight: "normal",
  fontWeight: "var(--ss-type-card-title-weight)",
};
const LIST: CSSProperties = {
  margin: 0,
  padding: 0,
  listStyle: "none",
  display: "flex",
  flexDirection: "column",
  gap: "calc(var(--ss-space-20) + var(--ss-space-2))",
};
const ROW: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-14)",
  textDecoration: "none",
  color: "inherit",
};
// The done tick is 28 wide and sits 2 in from each side, so every marker takes the same 32.
const DONE_MARK: CSSProperties = {
  display: "flex",
  marginInline: "var(--ss-space-2)",
};
const TEXT: CSSProperties = {
  flex: 1,
  display: "flex",
  flexDirection: "column",
};
const TITLE: CSSProperties = {
  fontSize: "var(--ss-type-phone-item-title-size)",
  lineHeight: "var(--ss-type-phone-item-title-line-height)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
  color: "var(--ss-color-ink)",
};
// A step still to come is a weight lighter (the board's 500, the medium weight the phone meta text uses).
const TITLE_TODO: CSSProperties = {
  ...TITLE,
  fontWeight: "var(--ss-type-phone-meta-weight)",
};
const DETAIL: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  color: "var(--ss-color-muted)",
};
const CHEVRON: CSSProperties = {
  display: "flex",
  color: "var(--ss-color-muted)",
};

export type TrainingScreenProps = {
  vm: TrainingVm;
  /** A step or "Carry on" was pressed. The router passes its own navigation here and prevents the page load. */
  onOpen?: (href: string, event: MouseEvent<HTMLElement>) => void;
};

function Step({
  step,
  number,
  onOpen,
}: {
  step: TrainingStepVm;
  number: number;
  onOpen: TrainingScreenProps["onOpen"];
}) {
  const mark =
    step.state === "done" ? (
      <span style={DONE_MARK}>
        <StepMarker state="done" surface="phone" />
      </span>
    ) : (
      <StepMarker state={step.state} n={number} surface="phone" />
    );
  const body = (
    <>
      {mark}
      <span style={TEXT}>
        <span style={step.state === "todo" ? TITLE_TODO : TITLE}>
          {step.title}
        </span>
        <span style={DETAIL}>{step.detail}</span>
      </span>
    </>
  );
  if (step.href === null) {
    return (
      <li>
        <div style={ROW}>{body}</div>
      </li>
    );
  }
  const href = step.href;
  return (
    <li>
      <a
        href={href}
        style={ROW}
        aria-current={step.state === "current" ? "step" : undefined}
        onClick={(event) => {
          // A modified click belongs to the browser (open in a new tab): it is not reported and not stopped.
          if (isPlainLeftClick(event)) onOpen?.(href, event);
        }}
      >
        {body}
        <span style={CHEVRON}>
          <Icon name="chevron-right" size={20} />
        </span>
      </a>
    </li>
  );
}

/** entrepreneur/Training: the five steps of joining, how far along, and one button to carry on. */
export function TrainingScreen({ vm, onOpen }: TrainingScreenProps) {
  const progress = t("entrepreneur.training.progress", {
    done: vm.done,
    total: vm.total,
  });
  return (
    <PhoneShell
      topBar={<PhoneTopBar meta={vm.name} />}
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            href={vm.carryOnHref}
            onClick={(event) => onOpen?.(vm.carryOnHref, event)}
          >
            {t("entrepreneur.training.carryOn")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={HEAD}>
        <PageTitle surface="phone">
          {t("entrepreneur.training.title")}
        </PageTitle>
        <div style={PROGRESS_ROW}>
          <div style={PROGRESS_BAR}>
            <ProgressBar
              value={vm.done}
              max={vm.total}
              label={progress}
              tone="success"
            />
          </div>
          <span style={COUNT}>{progress}</span>
        </div>
      </div>
      <ol style={LIST} aria-label={t("entrepreneur.training.listLabel")}>
        {vm.steps.map((step, index) => (
          <Step
            key={step.slug}
            step={step}
            number={index + 1}
            onOpen={onOpen}
          />
        ))}
      </ol>
    </PhoneShell>
  );
}
