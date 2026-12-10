import { Card } from "@signal-story/ui";
import type { CSSProperties } from "react";

// "Changes" (and "Changes to its instructions" on History): a date and what changed, newest first. Shared by the Rules and
// History pages, so it sits with the other shared agent parts and takes its heading.

const LIST: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  margin: 0,
  padding: 0,
  listStyle: "none",
};
const ROW: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-12)",
  padding: "var(--ss-space-10) 0",
  borderBottom: "1px solid var(--ss-color-hairline)",
};
// The board's last row is 8 tall at each side and has no rule.
const LAST: CSSProperties = {
  ...ROW,
  padding: "var(--ss-space-8) 0",
  borderBottom: "none",
};
const DATE: CSSProperties = {
  flex: "0 0 64px",
  fontSize: "var(--ss-type-admin-th-size)",
  fontWeight: "var(--ss-type-admin-th-weight)",
  color: "var(--ss-color-muted)",
};
const TEXT: CSSProperties = {
  flex: 1,
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  fontWeight: "var(--ss-type-phone-caption-weight)",
};

export type ChangesListProps = {
  title: string;
  changes: readonly { date: string; text: string }[];
};

export function ChangesList({ title, changes }: ChangesListProps) {
  return (
    <Card title={title}>
      <ul style={LIST}>
        {changes.map((change, index) => (
          <li
            // The list is read from the model in order, so the position is the identity.
            // biome-ignore lint/suspicious/noArrayIndexKey: fixed positions
            key={index}
            style={index === changes.length - 1 ? LAST : ROW}
          >
            <span style={DATE}>{change.date}</span>
            <span style={TEXT}>{change.text}</span>
          </li>
        ))}
      </ul>
    </Card>
  );
}
