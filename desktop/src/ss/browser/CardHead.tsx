import type { CSSProperties, ReactNode } from "react";

// The two-line head of a card that asks something: a small caps line over the question ("PUBLISHER ASKS" over "Schedule 3
// posts for Royal Funeral Services?"). The question is the card's heading.

const HEAD: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-4)",
};
const EYEBROW: CSSProperties = {
  fontSize: "var(--ss-type-eyebrow-size)",
  fontWeight: "var(--ss-type-eyebrow-weight)",
  letterSpacing: "var(--ss-type-eyebrow-tracking)",
  textTransform:
    "var(--ss-type-eyebrow-transform)" as CSSProperties["textTransform"],
  color: "var(--ss-color-muted)",
};
const HEADING: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-h2-admin-size)",
  lineHeight: "var(--ss-type-h2-admin-line-height)",
  fontWeight: "var(--ss-type-h2-admin-weight)",
};

export function CardHead({
  eyebrow,
  children,
}: {
  eyebrow: string;
  children: ReactNode;
}) {
  return (
    <div style={HEAD}>
      <span style={EYEBROW}>{eyebrow}</span>
      <h2 style={HEADING}>{children}</h2>
    </div>
  );
}
