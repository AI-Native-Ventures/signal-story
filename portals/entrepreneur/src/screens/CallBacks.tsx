import { CardLink, Icon } from "@signal-story/ui";
import type { CSSProperties } from "react";
import type { CallBacksVm } from "./CallBacks.vm.ts";
import { CallsFrame, type OpenLink } from "./CallsFrame.tsx";

const LIST: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-10)",
};
const BODY: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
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
const PLACE: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  color: "var(--ss-color-muted)",
};
const WHEN: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-8)",
  fontSize: "var(--ss-type-phone-name-size)",
  fontWeight: "var(--ss-type-phone-name-weight)",
};
const CLOCK: CSSProperties = {
  display: "flex",
  color: "var(--ss-color-accent-ink)",
};
const NOTE: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  color: "var(--ss-color-muted)",
};

export type CallBacksScreenProps = {
  vm: CallBacksVm;
  onOpen?: OpenLink;
};

/** entrepreneur/CallBacks: businesses that asked to be called later, soonest first, with the time and why. */
export function CallBacksScreen({ vm, onOpen }: CallBacksScreenProps) {
  return (
    <CallsFrame chrome={vm.chrome} tab="call_backs" onOpen={onOpen}>
      <div style={LIST}>
        {vm.rows.map((row) => (
          <CardLink
            key={row.id}
            surface="phone"
            href={row.href}
            selected={row.next}
            onClick={(event) => onOpen?.(row.href, event)}
          >
            <span style={BODY}>
              <span style={HEAD}>
                <span style={NAME}>{row.name}</span>
                <span style={PLACE}>{row.place}</span>
              </span>
              <span style={WHEN}>
                <span style={CLOCK}>
                  <Icon name="clock" size={18} />
                </span>
                {row.when}
              </span>
              <span style={NOTE}>{row.note}</span>
            </span>
          </CardLink>
        ))}
      </div>
    </CallsFrame>
  );
}
