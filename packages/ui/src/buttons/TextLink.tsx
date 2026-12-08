import type { MouseEvent, ReactNode } from "react";
import { linkProps } from "./link.ts";
import type { PreviewState } from "./state.ts";

export type TextLinkProps = {
  href: string;
  /** ink: underlined, in the text colour. muted: no underline, grey (breadcrumbs, back links). */
  tone?: "ink" | "muted";
  /** Takes the text size and weight of the line around it, as the breadcrumb links do (14 bold). */
  inheritText?: boolean;
  /** Looks disabled and cannot be followed (no `href`, `aria-disabled`). */
  disabled?: boolean;
  /** Gets the raw click. Call `preventDefault()` only when `isPlainLeftClick(event)`, so Cmd-click and Ctrl-click still open a new tab. */
  onClick?: (event: MouseEvent<HTMLElement>) => void;
  /** Story only: draws hover, pressed or focus without the pointer or keyboard. */
  previewState?: PreviewState;
  children: ReactNode;
};

export function TextLink({
  href,
  tone = "ink",
  inheritText = false,
  disabled = false,
  onClick,
  previewState,
  children,
}: TextLinkProps) {
  return (
    <a
      className="ss-text-link"
      data-tone={tone}
      data-text={inheritText ? "inherit" : undefined}
      data-preview={previewState}
      {...linkProps({ href, disabled, onClick })}
    >
      {children}
    </a>
  );
}
