import type { ReactNode } from "react";

/** Space between a panel's children, in px, from the spacing scale. */
export type PanelGap = 2 | 4 | 6 | 8 | 10 | 12 | 14;

type PanelBase = {
  /** Stack: children one under the other. Row: children side by side, centred, pushed apart. */
  layout?: "stack" | "row";
  gap?: PanelGap;
  children: ReactNode;
};

/**
 * admin neutral: grey, padding 12 14, radius 12. admin dashed: an empty slot or a suggestion, 1px dashed.
 * phone neutral: grey, padding 16, radius 16. phone outlined: 1.5px hairline. phone hero: the dark earnings card.
 */
export type PanelProps = PanelBase &
  (
    | { surface: "admin"; tone?: "neutral" | "dashed" }
    | { surface: "phone"; tone?: "neutral" | "outlined" | "hero" }
  );

/** A soft container for a short group of facts. */
export function Panel({ surface, tone = "neutral", layout = "stack", gap, children }: PanelProps) {
  return (
    <div
      className="ss-panel"
      data-surface={surface}
      data-tone={tone}
      data-layout={layout}
      style={gap === undefined ? undefined : { gap: `var(--ss-space-${gap})` }}
    >
      {children}
    </div>
  );
}
