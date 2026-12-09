import { Badge, type BadgeTone } from "@signal-story/ui";
import type { CSSProperties } from "react";

// The board draws a badge as plain inline text with a tint, so it adds nothing to the line it sits on. The library badge is a
// box, so this lifts its padding off the line and the row keeps the board's height.
const LINE: CSSProperties = {
  display: "inline-flex",
  // The badge's own padding is lifted off the line (3 above and below), so only its text sits on the baseline.
  margin: "calc(-1 * var(--ss-space-3)) 0",
};

export function InlineBadge({
  tone,
  children,
}: {
  tone: BadgeTone;
  children: string;
}) {
  return (
    <span style={LINE}>
      <Badge tone={tone}>{children}</Badge>
    </span>
  );
}
