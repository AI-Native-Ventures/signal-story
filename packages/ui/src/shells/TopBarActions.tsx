import { t } from "@signal-story/i18n";
import type { MouseEvent } from "react";
import { IconButton } from "../buttons/IconButton.tsx";
import { Avatar } from "../status/Avatar.tsx";
import { Dot } from "../status/Dot.tsx";

export type TopBarActionsProps = {
  helpHref: string;
  alertsHref: string;
  accountHref: string;
  /** Alerts nobody has opened. Above 0 the bell gets the orange unread dot and the link is named "Alerts, 2 new". */
  unread?: number;
  /** The signed-in person's initials, shown in the account link. */
  initials: string;
  onHelp?: (event: MouseEvent<HTMLElement>) => void;
  onAlerts?: (event: MouseEvent<HTMLElement>) => void;
  onAccount?: (event: MouseEvent<HTMLElement>) => void;
};

/**
 * The help, alerts and account cluster at the right of the entrepreneur top bar (pass it as `PhoneTopBar` `end`).
 * Three 44 px links: help and alerts are plain icon buttons, the account is the person's avatar.
 */
export function TopBarActions({
  helpHref,
  alertsHref,
  accountHref,
  unread = 0,
  initials,
  onHelp,
  onAlerts,
  onAccount,
}: TopBarActionsProps) {
  return (
    <>
      <IconButton icon="help-circle" label={t("shells.topBar.help")} size="plain" href={helpHref} onClick={onHelp} />
      <span className="ss-top-bar-actions__alerts">
        <IconButton
          icon="bell"
          label={unread > 0 ? t("shells.topBar.alertsUnread", { count: unread }) : t("shells.topBar.alerts")}
          size="plain"
          href={alertsHref}
          onClick={onAlerts}
        />
        {unread > 0 ? (
          <span className="ss-top-bar-actions__dot">
            <Dot tone="accent" size={9} ring />
          </span>
        ) : null}
      </span>
      <a className="ss-top-bar-actions__account" href={accountHref} aria-label={t("shells.topBar.account")} onClick={onAccount}>
        <Avatar initials={initials} size={32} tone="person" />
      </a>
    </>
  );
}
