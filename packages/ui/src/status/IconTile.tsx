import type { ReactNode } from "react";
import { Icon, type IconName } from "../icons/Icon.tsx";
import { tokens } from "../tokens/tokens.ts";

export type IconTileSize = 28 | 36 | 40 | 44 | 48 | 64 | 72 | 96;
export type IconTileTone = "neutral" | "accent-tint" | "info-tint" | "white" | "ink" | "danger" | "outline";

export type IconTileProps = {
  size: IconTileSize;
  tone?: IconTileTone;
  /** Admin lists draw the 44 tile as a rounded square (radius 12). Phone tiles are circles. */
  shape?: "circle" | "square";
  /** A stroke icon from the set, drawn at the size the boards use for this tile size. */
  icon?: IconName;
  /** Other art (the logo mark). Used instead of `icon`. */
  children?: ReactNode;
};

/** A round or rounded-square tile that holds one icon. Decorative: the text beside it names the thing. */
export function IconTile({ size, tone = "neutral", shape = "circle", icon, children }: IconTileProps) {
  return (
    <span className="ss-icon-tile" data-size={size} data-tone={tone} data-shape={shape} aria-hidden="true">
      {children ?? (icon ? <Icon name={icon} size={tokens.ladder["icon-tile"][String(size) as `${IconTileSize}`].icon} /> : null)}
    </span>
  );
}
