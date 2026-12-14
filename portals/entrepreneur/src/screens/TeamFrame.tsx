import { t } from "@signal-story/i18n";
import { PhoneTopBar, TabBar, TopBarActions } from "@signal-story/ui";
import type { MouseEvent } from "react";

/**
 * The frame every entrepreneur screen of the clients, earnings, guide and account groups shares: the top bar (back arrow
 * when the screen has one, the logo, help, alerts and the person's avatar) and the four tab bar items. It holds no state
 * of its own. The paths are the portal's routes; the wiring task passes `onNavigate` to move without a page load.
 */
export type TeamFrameVm = {
  /** The signed-in person's initials, drawn in the avatar ("TM"). */
  initials: string;
  /** Alerts nobody has opened. Above 0 the bell gets the orange dot and is named "Alerts, 2 new". */
  unreadAlerts: number;
};

export type TeamTab = "calls" | "clients" | "earnings" | "guide";

export const TEAM_PATHS = {
  calls: "/calls",
  clients: "/clients",
  earnings: "/earnings",
  guide: "/guide",
  help: "/help",
  alerts: "/alerts",
  account: "/me",
  link: "/link",
  chat: "/chat",
  statements: "/earnings/statements",
  bank: "/earnings/bank",
} as const;

export type TeamNavigate = (
  path: string,
  event: MouseEvent<HTMLElement>,
) => void;

export function TeamTopBar({
  frame,
  backHref,
  onNavigate,
}: {
  frame: TeamFrameVm;
  /** Draws the back arrow, a link to this path. */
  backHref?: string;
  onNavigate?: TeamNavigate;
}) {
  const go = (path: string) => (event: MouseEvent<HTMLElement>) =>
    onNavigate?.(path, event);
  return (
    <PhoneTopBar
      backHref={backHref}
      wordmark={backHref === undefined}
      onBack={backHref === undefined ? undefined : go(backHref)}
      end={
        <TopBarActions
          helpHref={TEAM_PATHS.help}
          alertsHref={TEAM_PATHS.alerts}
          accountHref={TEAM_PATHS.account}
          unread={frame.unreadAlerts}
          initials={frame.initials}
          onHelp={go(TEAM_PATHS.help)}
          onAlerts={go(TEAM_PATHS.alerts)}
          onAccount={go(TEAM_PATHS.account)}
        />
      }
    />
  );
}

export function TeamTabBar({
  active,
  onNavigate,
}: {
  active: TeamTab;
  onNavigate?: TeamNavigate;
}) {
  return (
    <TabBar
      active={active}
      onNavigate={(id, event) => onNavigate?.(TEAM_PATHS[id as TeamTab], event)}
      items={[
        {
          id: "calls",
          label: t("entrepreneur.team-frame.tabs.calls"),
          icon: "phone",
          href: TEAM_PATHS.calls,
        },
        {
          id: "clients",
          label: t("entrepreneur.team-frame.tabs.clients"),
          icon: "users",
          href: TEAM_PATHS.clients,
        },
        {
          id: "earnings",
          label: t("entrepreneur.team-frame.tabs.earnings"),
          icon: "card",
          href: TEAM_PATHS.earnings,
        },
        {
          id: "guide",
          label: t("entrepreneur.team-frame.tabs.guide"),
          icon: "book",
          href: TEAM_PATHS.guide,
        },
      ]}
    />
  );
}
