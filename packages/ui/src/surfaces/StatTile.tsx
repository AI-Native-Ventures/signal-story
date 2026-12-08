import type { ReactNode } from "react";

export type StatTileTone = "default" | "dark" | "attention";

export type StatTileProps = {
  /** What is counted: "Previews, last 30 days". */
  label: ReactNode;
  /** The number: "112", "R2,500". */
  value: ReactNode;
  /** Smaller text beside the value: "of 500 clients", "a month". */
  valueSuffix?: ReactNode;
  /** A line under the value. */
  caption?: ReactNode;
  /** Extra content under the caption, for example a progress bar or a link. */
  children?: ReactNode;
  /** Puts `children` before the caption (the dark tile draws its bar above the "to go" line). */
  captionLast?: boolean;
  /**
   * default: white card, one size on every page (padding 18, value 30/34).
   * dark: the ink tile for the goal. attention: the accent tint tile.
   */
  tone?: StatTileTone;
};

/** A number with its name, in a card. Read as a label and its value. */
export function StatTile({
  label,
  value,
  valueSuffix,
  caption,
  children,
  captionLast = false,
  tone = "default",
}: StatTileProps) {
  const captionNode =
    caption !== undefined ? <dd className="ss-stat-tile__caption">{caption}</dd> : null;
  const extraNode = children !== undefined ? <dd className="ss-stat-tile__extra">{children}</dd> : null;
  return (
    <dl className="ss-stat-tile" data-tone={tone}>
      <dt className="ss-stat-tile__label">{label}</dt>
      <dd className="ss-stat-tile__value">
        {value}
        {valueSuffix !== undefined ? (
          <>
            {" "}
            <span className="ss-stat-tile__suffix">{valueSuffix}</span>
          </>
        ) : null}
      </dd>
      {captionLast ? extraNode : captionNode}
      {captionLast ? captionNode : extraNode}
    </dl>
  );
}
