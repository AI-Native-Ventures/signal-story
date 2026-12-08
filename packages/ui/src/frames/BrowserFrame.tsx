import { t } from "@signal-story/i18n";
import type { ReactNode } from "react";

export type BrowserStripProps = {
  /** The address the agent is on, drawn in the address pill. */
  url: string;
};

/** The top strip of the agent's browser: three dots and the address pill. */
export function BrowserStrip({ url }: BrowserStripProps) {
  return (
    <div className="ss-browser-strip">
      <span className="ss-browser-strip__dots" aria-hidden="true">
        <span />
        <span />
        <span />
      </span>
      <span className="ss-browser-strip__url">{url}</span>
    </div>
  );
}

export type BrowserFrameProps = {
  url: string;
  /** Name of the frame for screen readers. Defaults to "Agent browser". */
  label?: string;
  /** A `BrowserBanner` under the strip. */
  banner?: ReactNode;
  /** The page the agent is looking at, usually a `BrowserPage`. */
  children?: ReactNode;
};

/**
 * What the agent's browser looks like: a framed window with an address strip, an optional full-width banner (the
 * agent says what it is doing, or hands the tab back) and the page under it. The frame is a plain group: the
 * buttons in its banner are real buttons.
 */
export function BrowserFrame({ url, label, banner, children }: BrowserFrameProps) {
  return (
    <div className="ss-browser-frame" role="group" aria-label={label ?? t("frames.browser.label")}>
      <BrowserStrip url={url} />
      {banner}
      {children}
    </div>
  );
}

/** The padded area under the strip and banner where the agent's page is drawn. */
export function BrowserPage({ children }: { children: ReactNode }) {
  return <div className="ss-browser-page">{children}</div>;
}
