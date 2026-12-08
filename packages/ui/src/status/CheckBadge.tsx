import { t } from "@signal-story/i18n";
import { Icon } from "../icons/Icon.tsx";
import { tokens } from "../tokens/tokens.ts";

export type CheckBadgeSize = 22 | 28 | 64;

export type CheckBadgeProps = {
  /** 22 is the admin step list, 28 the phone step list, 64 the "all done" screen. */
  size: CheckBadgeSize;
  /** Name for screen readers. Defaults to "Done". */
  label?: string;
  /** The tick repeats what the text beside it says (the big "all done" screen): hide it from screen readers. */
  decorative?: boolean;
};

/** A tick in a green circle: something is done. (A selected row is the choice-control Checkbox, not this.) */
export function CheckBadge({ size, label, decorative = false }: CheckBadgeProps) {
  const icon = tokens.ladder["check-badge"][String(size) as `${CheckBadgeSize}`].icon;
  return (
    <span
      className="ss-check-badge"
      data-size={size}
      {...(decorative ? { "aria-hidden": true } : { role: "img", "aria-label": label ?? t("status.done") })}
    >
      <Icon name="check" size={icon} />
    </span>
  );
}
