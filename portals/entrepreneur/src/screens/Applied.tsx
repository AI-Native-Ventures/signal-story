import { t } from "@signal-story/i18n";
import {
  CheckBadge,
  PhoneShell,
  PhoneTopBar,
  StepMarker,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import type { AppliedVm } from "./Applied.vm.ts";
import { EntryTitle } from "./EntryTitle.tsx";

// The steps have no library component yet (a phone journey with a title and a caption beside each marker), so the list
// takes the type tokens: the title is the item title role, the caption the caption role.
const STEPS: CSSProperties = {
  margin: 0,
  padding: 0,
  listStyle: "none",
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-18)",
};
const STEP: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-14)",
};
// The done tick is 28 wide and the numbered markers 32: the tick sits in the middle of a 32 wide slot.
const DONE_SLOT: CSSProperties = {
  flex: "none",
  width: 32,
  display: "flex",
  justifyContent: "center",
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
const TITLE_LATER: CSSProperties = {
  ...TITLE,
  fontWeight: "var(--ss-type-phone-meta-weight)",
};
const CAPTION: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  color: "var(--ss-color-muted)",
};

/** entrepreneur/Applied: we have your application, what happens next. */
export function AppliedScreen({ vm }: { vm: AppliedVm }) {
  return (
    <PhoneShell topBar={<PhoneTopBar />}>
      <EntryTitle
        gap={12}
        lead={<CheckBadge size={64} decorative />}
        title={t("entrepreneur.applied.title")}
        lede={t("entrepreneur.applied.lede", { decideWithin: vm.decideWithin })}
      />
      <ol style={STEPS}>
        <li style={STEP}>
          <span style={DONE_SLOT}>
            <StepMarker state="done" />
          </span>
          <span style={TEXT}>
            <span style={TITLE}>{t("entrepreneur.applied.steps.applied")}</span>
            <span style={CAPTION}>{vm.appliedOn}</span>
          </span>
        </li>
        <li style={STEP}>
          <StepMarker state="current" n={2} />
          <span style={TEXT}>
            <span style={TITLE}>{t("entrepreneur.applied.steps.decide")}</span>
            <span style={CAPTION}>
              {t("entrepreneur.applied.steps.decideWithin", {
                decideWithin: vm.decideWithin,
              })}
            </span>
          </span>
        </li>
        <li style={STEP}>
          <StepMarker state="todo" n={3} />
          <span style={TEXT}>
            <span style={TITLE_LATER}>
              {t("entrepreneur.applied.steps.sign")}
            </span>
          </span>
        </li>
        <li style={STEP}>
          <StepMarker state="todo" n={4} />
          <span style={TEXT}>
            <span style={TITLE_LATER}>
              {t("entrepreneur.applied.steps.training")}
            </span>
            <span style={CAPTION}>
              {t("entrepreneur.applied.steps.trainingMinutes", {
                minutes: vm.trainingMinutes,
              })}
            </span>
          </span>
        </li>
        <li style={STEP}>
          <StepMarker state="todo" n={5} />
          <span style={TEXT}>
            <span style={TITLE_LATER}>
              {t("entrepreneur.applied.steps.trial", { calls: vm.trialCalls })}
            </span>
          </span>
        </li>
        <li style={STEP}>
          <StepMarker state="todo" n={6} />
          <span style={TEXT}>
            <span style={TITLE_LATER}>
              {t("entrepreneur.applied.steps.list")}
            </span>
          </span>
        </li>
      </ol>
    </PhoneShell>
  );
}
