import { t } from "@signal-story/i18n";
import { CheckBadge, HairlineRow, StepMarker } from "@signal-story/ui";
import type { CSSProperties } from "react";

// The checks made before an agent posts: a tick in a green circle, the check in words, and an optional line under it. A
// check that did not pass shows the library's alert marker instead of the tick, so it is never left looking done.

const LIST: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  margin: 0,
  padding: 0,
};
const MARK: CSSProperties = { flex: "none", display: "flex", marginTop: "1px" };
const LABEL: CSSProperties = {
  flex: 1,
  fontSize: "var(--ss-type-admin-item-size)",
  fontWeight: "var(--ss-type-admin-item-weight)",
};
const DETAIL: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-helper-size)",
  fontWeight: "var(--ss-type-helper-weight)",
  color: "var(--ss-color-muted)",
};

export type CheckItem = {
  id: string;
  label: string;
  detail?: string;
  done: boolean;
};

export function CheckList({ items }: { items: readonly CheckItem[] }) {
  return (
    <ul style={LIST}>
      {items.map((item) => (
        <HairlineRow
          as="li"
          key={item.id}
          surface="admin"
          align="start"
          justify="start"
        >
          <span style={MARK}>
            {item.done ? (
              <CheckBadge size={22} />
            ) : (
              <StepMarker
                state="alert"
                surface="admin"
                label={t("p6.checkList.notDone")}
              />
            )}
          </span>
          <span style={LABEL}>
            {item.label}
            {item.detail ? <span style={DETAIL}>{item.detail}</span> : null}
          </span>
        </HairlineRow>
      ))}
    </ul>
  );
}
