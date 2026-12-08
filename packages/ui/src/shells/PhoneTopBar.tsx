import { t } from "@signal-story/i18n";
import type { MouseEvent, ReactNode } from "react";
import { IconButton } from "../buttons/IconButton.tsx";
import { Brand } from "./Brand.tsx";

export type PhoneTopBarProps = {
  /** Draws the back arrow, a link to this address. Left off on the top level screens. */
  backHref?: string;
  onBack?: (event: MouseEvent<HTMLElement>) => void;
  /** Draw "Signal Story" next to the mark. Default on. */
  wordmark?: boolean;
  /** Small grey text at the right: the business name, the trainee name or "3 of 5". */
  meta?: string;
  /** A cluster at the right (help, alerts, account). It sits 8 px past the padding so its 44 px targets line up with the edge. */
  end?: ReactNode;
};

/** The 56 high bar at the top of every phone screen: back arrow, logo, then a name or a cluster. A `header` landmark. */
export function PhoneTopBar({ backHref, onBack, wordmark = true, meta, end }: PhoneTopBarProps) {
  return (
    <header className="ss-phone-top-bar">
      {backHref !== undefined ? (
        <span className="ss-phone-top-bar__back">
          <IconButton icon="chevron-left" label={t("shells.topBar.back")} size="plain" href={backHref} onClick={onBack} />
        </span>
      ) : null}
      <Brand wordmark={wordmark} />
      {meta !== undefined ? <span className="ss-phone-top-bar__meta">{meta}</span> : null}
      {end !== undefined ? <span className="ss-phone-top-bar__end">{end}</span> : null}
    </header>
  );
}
