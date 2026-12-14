import { t } from "@signal-story/i18n";
import { Button, EmptyState, PhoneShell, PhoneTopBar } from "@signal-story/ui";
import type { MouseEvent } from "react";
import {
  CLIENT_TAB_HREFS,
  ClientTabBar,
  type ClientTabBarProps,
  type ClientTabId,
} from "./Payments.tsx";

/**
 * What the holding page needs. There is no board for it (Home, Posts and Photos arrive in Phase 4), so it takes a
 * plain props object instead of a view model with a fixture.
 */
export type HoldingScreenProps = {
  /** Which tab was opened. It is the tab shown as current. */
  tab: Exclude<ClientTabId, "plan">;
  /** The business, the grey name in the top bar. */
  businessName: string;
  onNavigate?: ClientTabBarProps["onNavigate"];
  /** "See my invoices" was pressed. The button is a link to My plan; this lets the router move without a page load. */
  onOpenPlan?: (event: MouseEvent<HTMLElement>) => void;
};

/**
 * The page the Home, Posts and Photos tabs open until Phase 4 replaces them: a plain "coming soon" built from library
 * parts, the tab bar still working, and a way to the one thing that is ready (the invoices).
 */
export function HoldingScreen({
  tab,
  businessName,
  onNavigate,
  onOpenPlan,
}: HoldingScreenProps) {
  return (
    <PhoneShell
      topBar={<PhoneTopBar meta={businessName} />}
      tabBar={<ClientTabBar active={tab} onNavigate={onNavigate} />}
    >
      <EmptyState
        icon="clock"
        title={t("client.holding.title")}
        description={t("client.holding.text")}
        action={
          <Button
            size="phone-56"
            variant="primary"
            href={CLIENT_TAB_HREFS.plan}
            onClick={onOpenPlan}
          >
            {t("client.holding.action")}
          </Button>
        }
      />
    </PhoneShell>
  );
}
