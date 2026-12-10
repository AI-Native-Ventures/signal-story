import { t } from "@signal-story/i18n";
import {
  Button,
  Card,
  HairlineRow,
  SettingRow,
  SettingsLayout,
  StepMarker,
} from "@signal-story/ui";
import { type CSSProperties, useId } from "react";
import { type SettingsFormProps, useSettingsForm } from "./SettingsForm.tsx";
import type { SettingsGuideVm, TrainingStepVm } from "./SettingsGuide.vm.ts";
import type { FormSectionSpec } from "./settingsForm.ts";

// admin/SettingsGuide: Settings, Training and guide: the five steps an entrepreneur does before starting (each with a Must
// pass switch), and the guide topics inside their app (each with the screen it opens from), with two switches. The switches
// are rows of the shared settings form, so Save sends every changed key in one call. "Edit", "Add a lesson" and "Add a topic"
// are drawn and open nothing yet (the editors come later).
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

const MUTED = "var(--ss-color-muted)";
const STEP_TEXT: CSSProperties = { flex: "1 1 240px", minWidth: 0 };
const STEP_TITLE: CSSProperties = {
  display: "block",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const STEP_DETAIL: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-admin-caption-size)",
  fontWeight: "var(--ss-type-admin-caption-weight)",
  color: MUTED,
};
const MUST_PASS: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-8)",
  fontSize: "var(--ss-type-admin-caption-size)",
  fontWeight: "var(--ss-type-admin-caption-weight)",
  color: MUTED,
};
const TOPIC_HEAD: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-14)",
  paddingBottom: "var(--ss-space-6)",
  borderBottom: "var(--ss-border-hairline)",
  fontSize: "var(--ss-type-admin-th-size)",
  fontWeight: "var(--ss-type-admin-th-weight)",
  color: MUTED,
};
const TOPIC_NAME: CSSProperties = {
  flex: "1 1 240px",
  minWidth: 0,
  fontSize: "var(--ss-type-admin-emphasis-size)",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const TOPIC_FROM: CSSProperties = {
  flex: "0 0 150px",
  fontSize: "var(--ss-type-admin-meta-size)",
  fontWeight: "var(--ss-type-admin-meta-weight)",
  color: MUTED,
};
const TOPIC_NAME_HEAD: CSSProperties = { flex: "1 1 240px" };
const TOPIC_FROM_HEAD: CSSProperties = { flex: "0 0 150px" };
const TOPIC_SPACER: CSSProperties = { width: "56px" };
const COLUMN: CSSProperties = { display: "flex", flexDirection: "column" };

const mustPassKey = (id: string) => `training.must_pass.${id}`;

function stepDetail(step: TrainingStepVm): string {
  switch (step.kind) {
    case "lesson":
      return t("settingsGuide.training.lesson", { minutes: step.minutes });
    case "quiz":
      return t("settingsGuide.training.quiz", {
        questions: step.questions,
        passAt: step.passAt,
      });
    case "practice":
      return t("settingsGuide.training.practice");
  }
}

export type SettingsGuideScreenProps = {
  vm: SettingsGuideVm;
  /** Called with each valid edit as it is made. */
  onChange?: SettingsFormProps["onChange"];
  /** Called once with every changed key (the batch). A rejection with `status: 403` turns the page read only. */
  onSave?: SettingsFormProps["onSave"];
  onUndo?: () => void;
};

/** Settings, Training and guide. */
export function SettingsGuideScreen({
  vm,
  onChange,
  onSave,
  onUndo,
}: SettingsGuideScreenProps) {
  const ids = useId();
  // The switches are the form's rows; the steps and topics around them are drawn here.
  const sections: FormSectionSpec[] = [
    {
      id: "switches",
      title: "",
      rows: [
        ...vm.steps.map((step) => ({
          kind: "switch" as const,
          key: mustPassKey(step.id),
          label: t("settingsGuide.training.mustPass"),
        })),
        {
          kind: "switch" as const,
          key: "guide.walk_through",
          label: t("settingsGuide.guide.walkThrough"),
        },
        {
          kind: "switch" as const,
          key: "guide.reread_on_change",
          label: t("settingsGuide.guide.reread"),
        },
      ],
    },
  ];
  const form = useSettingsForm({
    sections,
    values: vm.values,
    unsaved: vm.unsaved,
    readOnly: vm.readOnly,
    onChange,
    onSave,
    onUndo,
  });
  const walkId = `${ids}-walk`;
  const rereadId = `${ids}-reread`;
  return (
    <SettingsLayout
      active="guide"
      counts={vm.needsCount ? { needs: vm.needsCount } : undefined}
      heading={t("settingsGuide.title")}
      after={form.bar}
    >
      <Card
        title={t("settingsGuide.training.title")}
        action={
          // Drawn and opens nothing yet (the lesson editor comes later).
          <Button size="admin-34" variant="secondary">
            {t("settingsGuide.training.addLesson")}
          </Button>
        }
      >
        <div style={COLUMN}>
          {vm.steps.map((step, index) => {
            const titleId = `${ids}-title-${step.id}`;
            const passId = `${ids}-pass-${step.id}`;
            return (
              <HairlineRow key={step.id} surface="admin" gap={14} wrap>
                <StepMarker state="plain" surface="guide" n={index + 1} />
                <span style={STEP_TEXT}>
                  <span id={titleId} style={STEP_TITLE}>
                    {step.title}
                  </span>
                  <span style={STEP_DETAIL}>{stepDetail(step)}</span>
                </span>
                <span style={MUST_PASS}>
                  <span id={passId}>
                    {t("settingsGuide.training.mustPass")}
                  </span>
                  {/* Named "Must pass" and the step, so each of the five switches says which it is. */}
                  {form.controlFor(
                    mustPassKey(step.id),
                    `${passId} ${titleId}`,
                  )}
                </span>
                <Button size="admin-34" variant="secondary">
                  {t("settingsGuide.training.edit")}
                </Button>
              </HairlineRow>
            );
          })}
        </div>
      </Card>
      <Card
        title={t("settingsGuide.guide.title")}
        action={
          // Drawn and opens nothing yet (the topic editor comes later).
          <Button size="admin-34" variant="secondary">
            {t("settingsGuide.guide.addTopic")}
          </Button>
        }
      >
        <div style={TOPIC_HEAD}>
          <span style={TOPIC_NAME_HEAD}>{t("settingsGuide.guide.topic")}</span>
          <span style={TOPIC_FROM_HEAD}>
            {t("settingsGuide.guide.opensFrom")}
          </span>
          <span style={TOPIC_SPACER} />
        </div>
        <div style={COLUMN}>
          {vm.topics.map((topic) => (
            <HairlineRow key={topic.id} surface="admin" gap={14} wrap>
              <span style={TOPIC_NAME}>{topic.title}</span>
              <span style={TOPIC_FROM}>{topic.opensFrom}</span>
              <Button size="admin-34" variant="secondary">
                {t("settingsGuide.guide.edit")}
              </Button>
            </HairlineRow>
          ))}
        </div>
        <div style={COLUMN}>
          <SettingRow
            labelId={walkId}
            label={t("settingsGuide.guide.walkThrough")}
          >
            {form.controlFor("guide.walk_through", walkId)}
          </SettingRow>
          <SettingRow
            labelId={rereadId}
            label={t("settingsGuide.guide.reread")}
          >
            {form.controlFor("guide.reread_on_change", rereadId)}
          </SettingRow>
        </div>
      </Card>
    </SettingsLayout>
  );
}
