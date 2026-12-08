import type { ReactNode } from "react";

export type BrowserBannerProps = {
  /** attention: the agent is driving and has stopped. dark: it has stepped away and the tab is the person's. */
  tone: "attention" | "dark";
  /** The agent's picture, drawn before the message (an `AgentPortrait`; decorative when the message names the agent). */
  portrait?: ReactNode;
  /** What the agent says. It is announced when it appears. */
  children: ReactNode;
  /** Real buttons (`Button`), at the right. */
  actions?: ReactNode;
};

/** A full-width strip under the browser's address bar: the agent's message at the left, its buttons at the right. */
export function BrowserBanner({ tone, portrait, children, actions }: BrowserBannerProps) {
  return (
    <div className="ss-browser-banner" data-tone={tone}>
      <span className="ss-browser-banner__message" role="status">
        {portrait}
        {children}
      </span>
      {actions !== undefined ? <span className="ss-browser-banner__actions">{actions}</span> : null}
    </div>
  );
}
