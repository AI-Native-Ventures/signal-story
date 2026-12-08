import type { ReactNode } from "react";

export type StatTileTone = "default" | "dark" | "attention" | "soft" | "outlined";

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
   * soft: the compact grey tile (padding 12 14, value 22/28 over its label). outlined: the compact hairline tile
   * (label over a 20 value with a muted suffix).
   */
  tone?: StatTileTone;
  /** Soft tone only: the value in the success green ("Green" quality rating). Say it in the label too. */
  valueTone?: "success";
  /**
   * Outlined tone only: the whole tile is one link. It then reads as one line ("25 November run R20,200 from 33
   * clients") instead of a label and a value; put no other link or button inside it.
   */
  href?: string;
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
  valueTone,
  href,
}: StatTileProps) {
  const captionNode =
    caption !== undefined ? <dd className="ss-stat-tile__caption">{caption}</dd> : null;
  const extraNode = children !== undefined ? <dd className="ss-stat-tile__extra">{children}</dd> : null;
  const valueContent = (
    <>
      {value}
      {valueSuffix !== undefined ? (
        <>
          {" "}
          <span className="ss-stat-tile__suffix">{valueSuffix}</span>
        </>
      ) : null}
    </>
  );
  if (href !== undefined) {
    return (
      <a className="ss-stat-tile" data-tone={tone} data-link="true" href={href}>
        <span className="ss-stat-tile__label">{label}</span>
        <span className="ss-stat-tile__value">{valueContent}</span>
      </a>
    );
  }
  return (
    <dl className="ss-stat-tile" data-tone={tone} data-value-tone={valueTone}>
      <dt className="ss-stat-tile__label">{label}</dt>
      <dd className="ss-stat-tile__value">{valueContent}</dd>
      {captionLast ? extraNode : captionNode}
      {captionLast ? captionNode : extraNode}
    </dl>
  );
}
