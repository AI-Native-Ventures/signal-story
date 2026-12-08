import { tokens } from "../tokens/tokens.ts";
import { type IconName, heavyIcons, paths, unstrokedIcons } from "./paths.ts";

export type { IconName };

export type IconProps = {
  name: IconName;
  /** Size in px at the default 16px root. Rendered in rem so icons follow Cmd +/- zoom with the text. */
  size?: number;
  /** Stroke width in the 24x24 drawing. Defaults to the inventory value for the icon. */
  strokeWidth?: number;
  /** Accessible name. Without it the icon is decorative (aria-hidden) and the control around it carries the label. */
  title?: string;
};

const ROOT_PX = 16;

/**
 * One icon from the inventory set. Stroke colour is `currentColor`: set `color` on the icon or a parent.
 * The path markup is a fixed constant from paths.ts, never user input.
 */
export function Icon({ name, size = 20, strokeWidth, title }: IconProps) {
  const width =
    strokeWidth ??
    (heavyIcons.includes(name) ? tokens.icon.strokeWidth.heavy : tokens.icon.strokeWidth.default);
  const unstroked = unstrokedIcons.includes(name);
  const dimension = `${size / ROOT_PX}rem`;
  return (
    <svg
      viewBox="0 0 24 24"
      style={{ width: dimension, height: dimension, flex: "none" }}
      fill="none"
      stroke={unstroked ? "none" : "currentColor"}
      strokeWidth={unstroked ? undefined : width}
      strokeLinecap="round"
      strokeLinejoin="round"
      {...(title
        ? { role: "img", "aria-label": title }
        : { "aria-hidden": true, focusable: false })}
    >
      {title ? <title>{title}</title> : null}
      {/* biome-ignore lint/security/noDangerouslySetInnerHtml: constant markup from paths.ts */}
      <g dangerouslySetInnerHTML={{ __html: paths[name] }} />
    </svg>
  );
}
