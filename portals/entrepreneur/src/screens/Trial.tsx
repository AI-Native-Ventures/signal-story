import { t } from "@signal-story/i18n";
import { ProgressBar } from "@signal-story/ui";
import type { CSSProperties } from "react";
import { CallRows } from "./CallRow.tsx";
import { CallsFrame, type OpenLink } from "./CallsFrame.tsx";
import type { TrialVm } from "./Trial.vm.ts";

const CARD: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-10)",
  padding: "var(--ss-space-16)",
  borderRadius: "var(--ss-radius-16)",
  background: "var(--ss-color-accent-tint)",
  border: "var(--ss-border-attention-tint)",
};
const HEAD: CSSProperties = {
  display: "flex",
  justifyContent: "space-between",
  alignItems: "baseline",
};
const TITLE: CSSProperties = {
  fontSize: "var(--ss-type-phone-item-title-size)",
  fontWeight: "var(--ss-type-phone-name-weight)",
};
const COUNT: CSSProperties = {
  fontSize: "var(--ss-type-phone-name-size)",
  fontWeight: "var(--ss-type-phone-name-weight)",
};
const NOTE: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
};

export type TrialScreenProps = {
  vm: TrialVm;
  onOpen?: OpenLink;
};

/** entrepreneur/Trial: the first five calls. How many are made, what we do with them, and the ones still waiting. */
export function TrialScreen({ vm, onOpen }: TrialScreenProps) {
  const progress = t("entrepreneur.trial.progress", {
    made: vm.made,
    total: vm.total,
  });
  return (
    <CallsFrame chrome={vm.chrome} waiting={vm.rows.length} onOpen={onOpen}>
      <div style={CARD}>
        <div style={HEAD}>
          <span style={TITLE}>{t("entrepreneur.trial.title")}</span>
          <span style={COUNT}>{progress}</span>
        </div>
        <ProgressBar
          value={vm.made}
          max={vm.total}
          track="white"
          label={t("entrepreneur.trial.progressLabel", {
            title: t("entrepreneur.trial.title"),
            progress,
          })}
        />
        <span style={NOTE}>{t("entrepreneur.trial.note")}</span>
      </div>
      <CallRows rows={vm.rows} onOpen={onOpen} />
    </CallsFrame>
  );
}
