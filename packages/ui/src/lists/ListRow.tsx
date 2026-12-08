import type { MouseEvent, ReactNode } from "react";
import { type PreviewState, swallowClick } from "../buttons/state.ts";
import { Icon, type IconName } from "../icons/Icon.tsx";

export type ListRowProps = {
  href: string;
  /** Drawn in the round tile at the start of the row. Decorative: the text names the row. */
  icon: IconName;
  /** A second, muted line under the title. */
  caption?: ReactNode;
  /** Looks disabled and cannot be followed (no `href`, `aria-disabled`). */
  disabled?: boolean;
  onClick?: (event: MouseEvent<HTMLElement>) => void;
  /** Story only: draws hover, pressed or focus without the pointer or keyboard. */
  previewState?: PreviewState;
  /** The title. */
  children: ReactNode;
};

/**
 * A phone list row that is one link (phone.list-row): a 44 round icon tile, a title with an optional caption, and a
 * chevron, with a hairline under it. At least 44 high. Hover and press grow the row 8 past the list on each side.
 */
export function ListRow({ href, icon, caption, disabled = false, onClick, previewState, children }: ListRowProps) {
  return (
    <a
      className="ss-list-row"
      href={disabled ? undefined : href}
      aria-disabled={disabled ? true : undefined}
      data-preview={previewState}
      onClick={(event) => {
        if (swallowClick(event, disabled)) return;
        onClick?.(event);
      }}
    >
      <span className="ss-list-row__tile">
        <Icon name={icon} size={22} />
      </span>
      <span className="ss-list-row__text">
        <span className="ss-list-row__title">{children}</span>
        {caption ? <span className="ss-list-row__caption">{caption}</span> : null}
      </span>
      <span className="ss-list-row__chevron">
        <Icon name="chevron-right" size={20} />
      </span>
    </a>
  );
}
