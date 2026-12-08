import type { MouseEvent, ReactNode } from "react";
import { Icon, type IconName } from "../icons/Icon.tsx";
import { Spinner } from "./Spinner.tsx";
import { type PreviewState, swallowClick } from "./state.ts";

export type RowLinkProps = {
  href: string;
  /** site: 48 high, bold, the website blue. messages: 44 high, semibold, the messages blue. */
  tone: "site" | "messages";
  /** Drawn before the label. While loading the ring takes its place. */
  icon?: IconName;
  loading?: boolean;
  /** Looks disabled and cannot be followed (no `href`, `aria-disabled`). */
  disabled?: boolean;
  onClick?: (event: MouseEvent<HTMLElement>) => void;
  /** Story only: draws hover, pressed or focus without the pointer or keyboard. */
  previewState?: PreviewState;
  children: ReactNode;
};

/** A full-width link row under a card, with a hairline above it (phone.link.row-site, phone.link.row-messages). */
export function RowLink({
  href,
  tone,
  icon,
  loading = false,
  disabled = false,
  onClick,
  previewState,
  children,
}: RowLinkProps) {
  const blocked = disabled || loading;
  return (
    <a
      className="ss-row-link"
      data-tone={tone}
      data-loading={loading ? "true" : undefined}
      data-preview={previewState}
      href={disabled ? undefined : href}
      aria-disabled={disabled ? true : undefined}
      aria-busy={loading ? true : undefined}
      onClick={(event) => {
        if (swallowClick(event, blocked)) return;
        onClick?.(event);
      }}
    >
      {loading ? <Spinner /> : icon ? <Icon name={icon} size={20} /> : null}
      <span>{children}</span>
    </a>
  );
}
