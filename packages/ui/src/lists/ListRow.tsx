import type { MouseEvent, ReactNode } from "react";
import { linkProps } from "../buttons/link.ts";
import { type PreviewState, swallowClick } from "../buttons/state.ts";
import { Icon, type IconName } from "../icons/Icon.tsx";

type ListRowCommon = {
  /** Drawn in the round tile at the start of the row. Decorative: the text names the row. */
  icon: IconName;
  /** A second, muted line under the title. */
  caption?: ReactNode;
  /** Looks disabled and cannot be used (a link loses its `href`; a button stays focusable, with `aria-disabled`). */
  disabled?: boolean;
  /** Draws the hairline under the row. The last row of a list leaves it off (entrepreneur ClientCare). Defaults to true. */
  ruled?: boolean;
  /** Story only: draws hover, pressed or focus without the pointer or keyboard. */
  previewState?: PreviewState;
  /** The title. */
  children: ReactNode;
};

export type ListRowProps =
  | (ListRowCommon & {
      /** Where the row goes. Without `href` the row is a button (see below). */
      href: string;
      onClick?: (event: MouseEvent<HTMLElement>) => void;
    })
  | (ListRowCommon & {
      /** No `href`: the row does something on this page (opens a sheet, starts an action), so it is a `button`. */
      href?: undefined;
      onClick: (event: MouseEvent<HTMLElement>) => void;
    });

/**
 * A phone list row that is one link, or one button when it does something instead of going somewhere
 * (phone.list-row): a 44 round icon tile, a title with an optional caption, and a chevron, with a hairline under
 * it. At least 44 high. Hover and press grow the row 8 past the list on each side.
 */
export function ListRow(props: ListRowProps) {
  const { icon, caption, disabled = false, ruled = true, previewState, children } = props;
  const body = (
    <>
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
    </>
  );
  const common = {
    className: "ss-list-row",
    "aria-disabled": disabled ? true : undefined,
    "data-preview": previewState,
    "data-ruled": ruled ? undefined : "false",
    onClick: (event: MouseEvent<HTMLElement>) => {
      if (swallowClick(event, disabled)) return;
      props.onClick?.(event);
    },
  } as const;
  if (props.href === undefined) {
    return (
      <button type="button" {...common}>
        {body}
      </button>
    );
  }
  return (
    <a {...common} {...linkProps({ href: props.href, disabled, onClick: props.onClick })}>
      {body}
    </a>
  );
}
