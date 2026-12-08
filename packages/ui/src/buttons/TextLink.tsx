import type { MouseEvent, ReactNode } from "react";
import { type PreviewState, swallowClick } from "./state.ts";

export type TextLinkProps = {
  href: string;
  /** ink: underlined, in the text colour. muted: no underline, grey (breadcrumbs, back links). */
  tone?: "ink" | "muted";
  /** Looks disabled and cannot be followed (no `href`, `aria-disabled`). */
  disabled?: boolean;
  onClick?: (event: MouseEvent<HTMLElement>) => void;
  /** Story only: draws hover, pressed or focus without the pointer or keyboard. */
  previewState?: PreviewState;
  children: ReactNode;
};

export function TextLink({
  href,
  tone = "ink",
  disabled = false,
  onClick,
  previewState,
  children,
}: TextLinkProps) {
  return (
    <a
      className="ss-text-link"
      data-tone={tone}
      data-preview={previewState}
      href={disabled ? undefined : href}
      aria-disabled={disabled ? true : undefined}
      onClick={(event) => {
        if (swallowClick(event, disabled)) return;
        onClick?.(event);
      }}
    >
      {children}
    </a>
  );
}
