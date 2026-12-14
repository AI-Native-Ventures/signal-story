import { t } from "@signal-story/i18n";
import { TabBar, type TabBarLink } from "@signal-story/ui";
import type { MouseEvent } from "react";

export type PlanTab = "home" | "posts" | "photos" | "plan";

/** The four tabs of the client app, as the boards draw them, with the page each one opens. */
const TAB_HREFS: Record<PlanTab, string> = {
  home: "/home",
  posts: "/posts",
  photos: "/photos",
  plan: "/billing",
};

export type PlanTabBarProps = {
  /** The open tab. The plan screens are all "plan". */
  active: PlanTab;
  /** A plain click on a tab: the router navigates (and prevents the page load) here. Without it the tabs are links. */
  onNavigate?: (tab: PlanTab, event: MouseEvent<HTMLElement>) => void;
};

/** The client tab bar: Home, Posts, Photos, My plan. */
export function PlanTabBar({ active, onNavigate }: PlanTabBarProps) {
  const items: TabBarLink[] = [
    {
      id: "home",
      label: t("client.plan-tab-bar.home"),
      icon: "home",
      href: TAB_HREFS.home,
    },
    {
      id: "posts",
      label: t("client.plan-tab-bar.posts"),
      icon: "grid",
      href: TAB_HREFS.posts,
    },
    {
      id: "photos",
      label: t("client.plan-tab-bar.photos"),
      icon: "camera",
      href: TAB_HREFS.photos,
    },
    {
      id: "plan",
      label: t("client.plan-tab-bar.plan"),
      icon: "card",
      href: TAB_HREFS.plan,
    },
  ];
  return (
    <TabBar
      items={items}
      active={active}
      onNavigate={(id, event) => onNavigate?.(id as PlanTab, event)}
    />
  );
}
