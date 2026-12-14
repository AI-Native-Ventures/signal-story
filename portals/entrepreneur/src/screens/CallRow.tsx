import { t } from "@signal-story/i18n";
import { Badge, type BadgeTone, CardLink } from "@signal-story/ui";
import type { CSSProperties } from "react";
import type { CallRowVm, WaitingReason } from "./Calls.vm.ts";
import type { OpenLink } from "./CallsFrame.tsx";

const BODY: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-10)",
};
const HEAD: CSSProperties = {
  display: "flex",
  justifyContent: "space-between",
  alignItems: "baseline",
  gap: "var(--ss-space-10)",
};
const NAME: CSSProperties = {
  fontSize: "var(--ss-type-phone-item-title-size)",
  lineHeight: "var(--ss-type-phone-item-title-line-height)",
  fontWeight: "var(--ss-type-phone-name-weight)",
};
const AGE: CSSProperties = {
  fontSize: "var(--ss-type-helper-size)",
  color: "var(--ss-color-muted)",
};
const REASON_ROW: CSSProperties = {
  display: "flex",
  justifyContent: "space-between",
  alignItems: "center",
  gap: "var(--ss-space-10)",
};
const REASON: CSSProperties = {
  flex: "none",
  alignSelf: "flex-start",
  display: "flex",
};
const PLACE: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  color: "var(--ss-color-muted)",
};
const EARN: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  fontWeight: "var(--ss-type-phone-option-title-weight)",
};

const TONE: Record<WaitingReason, BadgeTone> = {
  asked_for_person: "info",
  preview_not_opened: "attention",
  offer_ignored: "neutral",
};

/** One waiting business: its name and how long it has waited, why it is on the list, where it is, and what she earns. */
export function CallRow({
  row,
  onOpen,
}: {
  row: CallRowVm;
  onOpen?: OpenLink;
}) {
  return (
    <CardLink
      surface="phone"
      href={row.href}
      onClick={(event) => onOpen?.(row.href, event)}
    >
      <span style={BODY}>
        <span style={HEAD}>
          <span style={NAME}>{row.name}</span>
          <span style={AGE}>{row.age}</span>
        </span>
        <span style={REASON_ROW}>
          <span style={REASON}>
            <Badge tone={TONE[row.reason]}>
              {t(`entrepreneur.call-row.reasons.${row.reason}`)}
            </Badge>
          </span>
          <span style={PLACE}>{row.place}</span>
        </span>
        <span style={EARN}>{row.earn}</span>
      </span>
    </CardLink>
  );
}

const LIST: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-10)",
};

/** The list of waiting businesses, in the order the server sent them. */
export function CallRows({
  rows,
  onOpen,
}: {
  rows: readonly CallRowVm[];
  onOpen?: OpenLink;
}) {
  return (
    <div style={LIST}>
      {rows.map((row) => (
        <CallRow key={row.id} row={row} onOpen={onOpen} />
      ))}
    </div>
  );
}
