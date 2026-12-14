import { t } from "@signal-story/i18n";
import {
  Button,
  ListRow,
  Notice,
  PhoneShell,
  PhoneTopBar,
  TabBar,
  type TabBarLink,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import { type HomeVm, formatRand } from "./Home.vm.ts";

// Text has no library component yet, so it takes the type tokens: the address line is the board's 20 over 26 bold
// (title-md), the banner sentence is the 15 over 22 body-sm role.
const ADDRESS: CSSProperties = {
  fontSize: "var(--ss-type-title-md-size)",
  lineHeight: "var(--ss-type-title-md-line-height)",
  fontWeight: "var(--ss-type-title-md-weight)",
};
const SENTENCE: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
};
const LIST: CSSProperties = { display: "flex", flexDirection: "column" };

// Where each row goes. The router (the wiring task) owns the real paths; these are the portal's own addresses.
const ROUTES = {
  home: "/",
  posts: "/posts",
  photos: "/photos",
  plan: "/billing",
  details: "/details",
  brand: "/brand",
  change: "/change",
  refer: "/refer",
  talk: "/chat",
  fixPayment: "/fix-payment",
} as const;

/** "3 new posts are ready", "1 new post is ready" (singular key for exactly 1), "No new posts yet" for none. */
function newPostsText(count: number): string {
  if (count === 0) return t("client.home.rows.newPostsNone");
  if (count === 1) return t("client.home.rows.newPostsOne", { count });
  return t("client.home.rows.newPosts", { count });
}

function newMessagesText(count: number): string {
  if (count === 0) return t("client.home.rows.newMessagesNone");
  if (count === 1) return t("client.home.rows.newMessagesOne", { count });
  return t("client.home.rows.newMessages", { count });
}

function retryText(days: number | null): string {
  if (days === null) return t("client.home.failed.retryNone");
  if (days === 1) return t("client.home.failed.retryOne", { days });
  return t("client.home.failed.retry", { days });
}

function Banner({ vm }: { vm: HomeVm }) {
  if (vm.state === "live") {
    return (
      <Notice
        surface="phone"
        tone="success"
        title={t("client.home.live.title")}
      >
        <span style={ADDRESS}>{vm.address}</span>
        <Button
          size="phone-44"
          variant="secondary"
          href={`https://${vm.address}`}
        >
          {t("client.home.live.open")}
        </Button>
      </Notice>
    );
  }
  if (vm.state === "failed") {
    return (
      <Notice
        surface="phone"
        tone="danger"
        title={t("client.home.failed.title")}
      >
        <span style={SENTENCE}>{retryText(vm.nextRetryInDays)}</span>
        <Button size="phone-56" href={ROUTES.fixPayment}>
          {t("client.home.failed.fix")}
        </Button>
      </Notice>
    );
  }
  return (
    <Notice surface="phone" tone="danger" title={t("client.home.paused.title")}>
      <span style={SENTENCE}>{t("client.home.paused.text")}</span>
      <Button size="phone-56" href={ROUTES.fixPayment}>
        {t("client.home.paused.pay", { amount: formatRand(vm.dueCents) })}
      </Button>
    </Notice>
  );
}

/**
 * client/Home, HomeFailed and HomePaused: one layout. A banner on top (the site is live, the payment failed, the site is
 * paused), the six rows, then the tab bar. A taken down site uses the paused state (plan gap G1, see `homeStateOf`).
 */
export function HomeScreen({ vm }: { vm: HomeVm }) {
  const tabs: TabBarLink[] = [
    {
      id: "home",
      label: t("client.home.tabs.home"),
      icon: "home",
      href: ROUTES.home,
    },
    {
      id: "posts",
      label: t("client.home.tabs.posts"),
      icon: "grid",
      href: ROUTES.posts,
    },
    {
      id: "photos",
      label: t("client.home.tabs.photos"),
      icon: "camera",
      href: ROUTES.photos,
    },
    {
      id: "plan",
      label: t("client.home.tabs.plan"),
      icon: "card",
      href: ROUTES.plan,
    },
  ];
  return (
    <PhoneShell
      topBar={<PhoneTopBar meta={vm.business} />}
      tabBar={<TabBar items={tabs} active="home" />}
    >
      <Banner vm={vm} />
      <div style={LIST}>
        <ListRow
          icon="grid"
          href={ROUTES.posts}
          caption={newPostsText(vm.newPosts)}
        >
          {t("client.home.rows.posts")}
        </ListRow>
        <ListRow
          icon="storefront"
          href={ROUTES.details}
          caption={t("client.home.rows.detailsCaption")}
        >
          {t("client.home.rows.details")}
        </ListRow>
        <ListRow
          icon="palette"
          href={ROUTES.brand}
          caption={t("client.home.rows.brandCaption")}
        >
          {t("client.home.rows.brand")}
        </ListRow>
        <ListRow
          icon="pencil"
          href={ROUTES.change}
          caption={t("client.home.rows.changeCaption")}
        >
          {t("client.home.rows.change")}
        </ListRow>
        <ListRow
          icon="gift"
          href={ROUTES.refer}
          caption={t("client.home.rows.referCaption")}
        >
          {t("client.home.rows.refer")}
        </ListRow>
        <ListRow
          icon="message"
          href={ROUTES.talk}
          ruled={false}
          caption={newMessagesText(vm.newMessages)}
        >
          {t("client.home.rows.talk")}
        </ListRow>
      </div>
    </PhoneShell>
  );
}
