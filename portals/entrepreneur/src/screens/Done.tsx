import { t } from "@signal-story/i18n";
import { Badge, type BadgeTone, HairlineRow } from "@signal-story/ui";
import type { CSSProperties } from "react";
import { CallsFrame, type OpenLink } from "./CallsFrame.tsx";
import type { DoneOutcome, DoneVm } from "./Done.vm.ts";

const LIST: CSSProperties = { display: "flex", flexDirection: "column" };
const TEXT: CSSProperties = {
  flex: 1,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
};
const NAME: CSSProperties = {
  fontSize: "var(--ss-type-phone-option-title-size)",
  lineHeight: "var(--ss-type-phone-option-title-line-height)",
  fontWeight: "var(--ss-type-phone-option-title-weight)",
};
const LINE: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  color: "var(--ss-color-muted)",
};
const STATUS: CSSProperties = {
  flex: "none",
  alignSelf: "flex-start",
  display: "flex",
};

const TONE: Record<DoneOutcome, BadgeTone> = {
  paid: "success",
  waiting_to_pay: "attention",
  wants_change: "info",
  no_answer: "neutral",
  not_interested: "neutral",
};

export type DoneScreenProps = {
  vm: DoneVm;
  onOpen?: OpenLink;
};

/** entrepreneur/Done: finished businesses, newest first as the server ordered them, each with how it ended. */
export function DoneScreen({ vm, onOpen }: DoneScreenProps) {
  const last = vm.rows.length - 1;
  return (
    <CallsFrame chrome={vm.chrome} tab="done" onOpen={onOpen}>
      <div style={LIST}>
        {vm.rows.map((row, index) => (
          <HairlineRow key={row.id} surface="phone" ruled={index !== last}>
            <span style={TEXT}>
              <span style={NAME}>{row.name}</span>
              <span style={LINE}>{row.line}</span>
            </span>
            <span style={STATUS}>
              <Badge tone={TONE[row.outcome]}>
                {t(`entrepreneur.done.outcomes.${row.outcome}`)}
              </Badge>
            </span>
          </HairlineRow>
        ))}
      </div>
    </CallsFrame>
  );
}
