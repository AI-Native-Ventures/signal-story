import type { ReactNode } from "react";

/** Space between a panel's children, in px, from the spacing scale. */
export type PanelGap = 2 | 4 | 6 | 8 | 10 | 12 | 14;

type PanelBase = {
  /** Stack: children one under the other. Row: children side by side, centred, pushed apart. */
  layout?: "stack" | "row";
  gap?: PanelGap;
  /** Grows to the height and width its parent column or row gives it (`flex: 1`), so tiles in a row stay level. */
  fill?: boolean;
  children: ReactNode;
};

/**
 * admin neutral: grey, padding 12 14, radius 12. admin outlined: padding 14 16, radius 12, 1px hairline.
 * admin dashed: an empty slot or a suggestion, 1px dashed.
 * phone neutral: grey, padding 16, radius 16. phone outlined: 1.5px hairline. phone hero: the dark earnings card.
 */
export type PanelProps = PanelBase &
  (
    | { surface: "admin"; tone?: "neutral" | "outlined" | "dashed" }
    | { surface: "phone"; tone?: "neutral" | "outlined" | "hero" }
  );

/** A soft container for a short group of facts. */
export function Panel({ surface, tone = "neutral", layout = "stack", gap, fill = false, children }: PanelProps) {
  return (
    <div
      className="ss-panel"
      data-surface={surface}
      data-tone={tone}
      data-layout={layout}
      data-fill={fill ? "true" : undefined}
      style={gap === undefined ? undefined : { gap: `var(--ss-space-${gap})` }}
    >
      {children}
    </div>
  );
}
