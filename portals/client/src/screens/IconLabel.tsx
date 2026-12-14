import { Icon, type IconName } from "@signal-story/ui";
import type { CSSProperties, ReactNode } from "react";

export type IconLabelProps = {
  icon: IconName;
  /** The icon's size in px, as the board draws it. */
  size: 18 | 22;
  /** Space between the icon and the label in px, as the board draws it. */
  gap: 6 | 10;
  children: ReactNode;
};

/**
 * An icon before a button's label, spaced as the board spaces it. The button's own `icon` prop uses the library's
 * size and gap, which are not the ones these boards draw.
 */
export function IconLabel({ icon, size, gap, children }: IconLabelProps) {
  const style: CSSProperties = {
    display: "flex",
    alignItems: "center",
    gap,
  };
  return (
    <span style={style}>
      <Icon name={icon} size={size} />
      {children}
    </span>
  );
}
