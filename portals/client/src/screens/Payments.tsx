import { t } from "@signal-story/i18n";
import {
  Badge,
  Button,
  HairlineRow,
  Icon,
  IconTile,
  PageTitle,
  Panel,
  PhoneShell,
  PhoneTopBar,
  TabBar,
  type TabBarLink,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import type { PaymentsVm } from "./Payments.vm.ts";

/** The four tabs of the signed-in client app, as `TabBar` takes them. */
export type ClientTabId = "home" | "posts" | "photos" | "plan";

/**
 * Where each tab goes. Home, Posts and Photos open the holding page until Phase 4 builds them; My plan opens the
 * plan (and from it the invoices). The router task replaces these with its own routes, in this one place.
 */
export const CLIENT_TAB_HREFS: Record<ClientTabId, string> = {
  home: "/home",
  posts: "/posts",
  photos: "/photos",
  plan: "/plan",
};

export type ClientTabBarProps = {
  /** The tab of the page on screen. */
  active: ClientTabId;
  /** A plain left click on a tab. Call `preventDefault()` to move without a page load. */
  onNavigate?: (id: ClientTabId, event: MouseEvent<HTMLElement>) => void;
};

/** The bottom tab bar every signed-in client screen shares: Home, Posts, Photos, My plan. */
export function ClientTabBar({ active, onNavigate }: ClientTabBarProps) {
  const items: TabBarLink[] = [
    {
      id: "home",
      label: t("client.payments.tabs.home"),
      icon: "home",
      href: CLIENT_TAB_HREFS.home,
    },
    {
      id: "posts",
      label: t("client.payments.tabs.posts"),
      icon: "grid",
      href: CLIENT_TAB_HREFS.posts,
    },
    {
      id: "photos",
      label: t("client.payments.tabs.photos"),
      icon: "camera",
      href: CLIENT_TAB_HREFS.photos,
    },
    {
      id: "plan",
      label: t("client.payments.tabs.plan"),
      icon: "card",
      href: CLIENT_TAB_HREFS.plan,
    },
  ];
  return (
    <TabBar
      items={items}
      active={active}
      onNavigate={(id, event) => onNavigate?.(id as ClientTabId, event)}
    />
  );
}

const TITLE_BLOCK: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-6)",
};
const INTRO: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  fontWeight: "var(--ss-type-phone-body-sm-weight)",
  color: "var(--ss-color-muted)",
};
const FACT: CSSProperties = {
  display: "flex",
  justifyContent: "space-between",
  gap: "var(--ss-space-12)",
  fontSize: "var(--ss-type-phone-body-size)",
  lineHeight: "var(--ss-type-phone-body-line-height)",
};
const FACT_LABEL: CSSProperties = { color: "var(--ss-color-muted)" };
const FACT_DATE: CSSProperties = {
  fontWeight: "var(--ss-type-phone-item-title-weight)",
  textAlign: "right",
};
const FACT_AMOUNT: CSSProperties = {
  fontWeight: "var(--ss-type-phone-strong-weight)",
  textAlign: "right",
};
const LIST: CSSProperties = { display: "flex", flexDirection: "column" };
const ROW_TEXT: CSSProperties = {
  flex: 1,
  display: "flex",
  flexDirection: "column",
};
const ROW_DATE: CSSProperties = {
  fontSize: "var(--ss-type-phone-item-title-size)",
  lineHeight: "var(--ss-type-phone-item-title-line-height)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
};
const ROW_NOTE: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  fontWeight: "var(--ss-type-phone-caption-weight)",
  color: "var(--ss-color-muted)",
};
const CHEVRON: CSSProperties = {
  flex: "none",
  display: "flex",
  color: "var(--ss-color-muted)",
};
const EMPTY: CSSProperties = { ...INTRO };
// The board draws its last row with no padding, so that row sits 12 closer to the one above and to what follows.
const LAST_ROW: CSSProperties = { margin: "-12px 0" };

export type PaymentsScreenProps = {
  vm: PaymentsVm;
  /** "Load more" was pressed. Gets the cursor from `vm.next`. */
  onLoadMore?: (cursor: string) => void;
  /** "Change the business details on my invoices" was pressed. */
  onChangeDetails?: () => void;
  onBack?: (event: MouseEvent<HTMLElement>) => void;
  onNavigate?: ClientTabBarProps["onNavigate"];
};

/** client/Payments (board "Invoices and receipts"): what is due next, and an invoice and receipt per payment. */
export function PaymentsScreen({
  vm,
  onLoadMore,
  onChangeDetails,
  onBack,
  onNavigate,
}: PaymentsScreenProps) {
  return (
    <PhoneShell
      topBar={
        <PhoneTopBar
          backHref={vm.backHref}
          onBack={onBack}
          meta={vm.businessName}
        />
      }
      tabBar={<ClientTabBar active="plan" onNavigate={onNavigate} />}
    >
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">{t("client.payments.title")}</PageTitle>
        <p style={INTRO}>{t("client.payments.intro")}</p>
      </div>
      {vm.nextPayment === undefined ? null : (
        <Panel surface="phone" gap={8}>
          <div style={FACT}>
            <span style={FACT_LABEL}>{t("client.payments.next")}</span>
            <span style={FACT_DATE}>{vm.nextPayment.date}</span>
          </div>
          <div style={FACT}>
            <span style={FACT_LABEL}>{t("client.payments.amount")}</span>
            <span style={FACT_AMOUNT}>{vm.nextPayment.amount}</span>
          </div>
        </Panel>
      )}
      {vm.rows.length === 0 ? (
        <p style={EMPTY}>{t("client.payments.empty")}</p>
      ) : (
        <div style={LIST}>
          {vm.rows.map((row, index) => (
            <div
              key={row.id}
              style={
                index > 0 && index === vm.rows.length - 1 ? LAST_ROW : undefined
              }
            >
              <HairlineRow
                as="a"
                href={row.href}
                surface="phone"
                ruled={index < vm.rows.length - 1}
              >
                <IconTile size={44} icon="file-text" />
                <span style={ROW_TEXT}>
                  <span style={ROW_DATE}>{row.date}</span>
                  <span
                    style={
                      index === vm.rows.length - 1
                        ? // The board's last row link sets 600 that its note line inherits; drawn as on the board.
                          {
                            ...ROW_NOTE,
                            fontWeight:
                              "var(--ss-type-phone-item-title-weight)",
                          }
                        : ROW_NOTE
                    }
                  >
                    {t("client.payments.row", { amount: row.amount })}
                  </span>
                </span>
                <Badge tone="success">{t("client.payments.paid")}</Badge>
                <span style={CHEVRON}>
                  <Icon name="chevron-right" size={20} />
                </span>
              </HairlineRow>
            </div>
          ))}
        </div>
      )}
      {vm.next === undefined ? null : (
        <Button
          size="phone-44"
          variant="secondary"
          loading={vm.loadingMore}
          onClick={() => {
            if (vm.loadingMore || vm.next === undefined) return;
            onLoadMore?.(vm.next);
          }}
        >
          {t("client.payments.loadMore")}
        </Button>
      )}
      <Button
        size="phone-text"
        variant="ghost"
        fullWidth
        onClick={() => onChangeDetails?.()}
      >
        {t("client.payments.changeDetails")}
      </Button>
    </PhoneShell>
  );
}
