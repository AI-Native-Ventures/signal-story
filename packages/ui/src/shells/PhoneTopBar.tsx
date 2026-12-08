import { t } from "@signal-story/i18n";
import type { MouseEvent, ReactNode } from "react";
import { IconButton } from "../buttons/IconButton.tsx";
import { Brand } from "./Brand.tsx";

export type PhoneTopBarProps = {
  /** Draws the back arrow, a link to this address. Left off on the top level screens. */
  backHref?: string;
  onBack?: (event: MouseEvent<HTMLElement>) => void;
  /** Draw "Signal Story" next to the mark. Default on. Ignored when `title` is set. */
  wordmark?: boolean;
  /** Small grey text at the right: the business name, the trainee name or "3 of 5". */
  meta?: string;
  /** A cluster at the right (help, alerts, account: see `TopBarActions`). It sits 8 px past the padding so its 44 px targets line up with the edge. */
  end?: ReactNode;
  /**
   * The chat bar: a two line title (a name and a grey line under it) takes the place of the logo, and `callHref` draws
   * the round call link at the right. Use with `backHref`.
   */
  title?: string;
  subtitle?: string;
  callHref?: string;
  onCall?: (event: MouseEvent<HTMLElement>) => void;
};

/**
 * The 56 high bar at the top of every phone screen: back arrow, logo, then a name or a cluster. A `header` landmark.
 * With `title` it is the chat bar instead: back arrow, name and subtitle, call link.
 */
export function PhoneTopBar({
  backHref,
  onBack,
  wordmark = true,
  meta,
  end,
  title,
  subtitle,
  callHref,
  onCall,
}: PhoneTopBarProps) {
  const chat = title !== undefined;
  return (
    <header className="ss-phone-top-bar" data-layout={chat ? "chat" : undefined}>
      {backHref !== undefined ? (
        <span className="ss-phone-top-bar__back">
          <IconButton icon="chevron-left" label={t("shells.topBar.back")} size="plain" href={backHref} onClick={onBack} />
        </span>
      ) : null}
      {chat ? (
        <span className="ss-phone-top-bar__title">
          <span className="ss-phone-top-bar__name">{title}</span>
          {subtitle !== undefined ? <span className="ss-phone-top-bar__subtitle">{subtitle}</span> : null}
        </span>
      ) : (
        <Brand wordmark={wordmark} />
      )}
      {callHref !== undefined ? (
        <span className="ss-phone-top-bar__call">
          <IconButton icon="phone" label={t("shells.topBar.call")} size="plain" href={callHref} onClick={onCall} />
        </span>
      ) : null}
      {meta !== undefined ? <span className="ss-phone-top-bar__meta">{meta}</span> : null}
      {end !== undefined ? <span className="ss-phone-top-bar__end">{end}</span> : null}
    </header>
  );
}
