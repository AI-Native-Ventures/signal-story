import { t } from "@signal-story/i18n";
import {
  Button,
  CheckBadge,
  HairlineRow,
  IconTile,
  PageTitle,
  Panel,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import { SUBTITLE } from "./callStyles.ts";
import { type TrialFeedbackVm, trialRows } from "./TrialFeedback.vm.ts";

// Text has no library component yet, so it takes the type tokens.
const HEAD: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-4)",
};
const ROWS: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  margin: 0,
  padding: 0,
  listStyle: "none",
};
const ROW_TEXT: CSSProperties = {
  flex: 1,
  display: "flex",
  flexDirection: "column",
};
const ROW_TITLE: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-size)",
  lineHeight: "var(--ss-type-phone-body-line-height)",
  fontWeight: "var(--ss-type-phone-option-title-weight)",
};
const ROW_DETAIL: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  color: "var(--ss-color-muted)",
};
const NOTE_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-badge-size)",
  fontWeight: "var(--ss-type-badge-weight)",
  color: "var(--ss-color-muted)",
  textTransform: "uppercase",
};
const NOTE_TEXT: CSSProperties = {
  fontSize: "var(--ss-type-phone-bubble-size)",
  lineHeight: "var(--ss-type-phone-bubble-line-height)",
};

export type TrialFeedbackScreenProps = {
  vm: TrialFeedbackVm;
  /** The back arrow and the button call this with their address on a click. Without it they are plain links. */
  onNavigate?: (href: string, event: MouseEvent<HTMLElement>) => void;
};

/** entrepreneur/TrialFeedback: the four checks of one trial call, the note from Signal Story, and the way to the next call. */
export function TrialFeedbackScreen({
  vm,
  onNavigate,
}: TrialFeedbackScreenProps) {
  const go = (href: string) => (event: MouseEvent<HTMLElement>) =>
    onNavigate?.(href, event);
  const last = vm.n >= vm.of;
  return (
    <PhoneShell
      topBar={
        <PhoneTopBar
          backHref={vm.backHref}
          onBack={go(vm.backHref)}
          meta={vm.name}
        />
      }
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            href={vm.nextHref}
            onClick={go(vm.nextHref)}
          >
            {last
              ? t("entrepreneur.trial-feedback.backToTrial")
              : t("entrepreneur.trial-feedback.next", { n: vm.n + 1 })}
          </Button>
        </StickyFooter>
      }
    >
      <div style={HEAD}>
        <PageTitle surface="phone">
          {t("entrepreneur.trial-feedback.title", { n: vm.n, of: vm.of })}
        </PageTitle>
        <p style={SUBTITLE}>
          {t("entrepreneur.trial-feedback.subtitle", {
            business: vm.business,
            outcome: t(`entrepreneur.trial-feedback.outcome.${vm.result}`),
          })}
        </p>
      </div>
      <ul style={ROWS}>
        {trialRows(vm.checks).map((row) => (
          <HairlineRow
            as="li"
            key={row.id}
            surface="phone"
            align="start"
            justify="start"
          >
            {row.done ? (
              <CheckBadge size={28} />
            ) : (
              <IconTile size={28} tone="accent-tint" icon="alert-triangle" />
            )}
            <span style={ROW_TEXT}>
              <span style={ROW_TITLE}>
                {row.done
                  ? t(`entrepreneur.trial-feedback.rows.${row.id}.done`)
                  : t(`entrepreneur.trial-feedback.rows.${row.id}.todo`)}
              </span>
              {!row.done && row.id !== "helpful" ? (
                <span style={ROW_DETAIL}>
                  {t(`entrepreneur.trial-feedback.rows.${row.id}.detail`)}
                </span>
              ) : null}
            </span>
          </HairlineRow>
        ))}
      </ul>
      {vm.note !== null && vm.note.trim() !== "" ? (
        <Panel surface="phone" gap={6}>
          <span style={NOTE_LABEL}>
            {t("entrepreneur.trial-feedback.noteLabel")}
          </span>
          <span style={NOTE_TEXT}>{vm.note}</span>
        </Panel>
      ) : null}
    </PhoneShell>
  );
}
