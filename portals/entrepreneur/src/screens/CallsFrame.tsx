import { t } from "@signal-story/i18n";
import {
  isPlainLeftClick,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  TabBar,
  TopBarActions,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent, ReactNode } from "react";
import { CALLS_PATHS, type CallsChrome } from "./Calls.vm.ts";

/** Which tab of "Your calls" is open. */
export type CallsTab = "to_call" | "call_backs" | "done";

/** A link was pressed. The router passes its own navigation here, and calls `preventDefault()` to stay on the page. */
export type OpenLink = (href: string, event: MouseEvent<HTMLElement>) => void;

const TABS: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-4)",
  padding: "var(--ss-space-4)",
  borderRadius: "var(--ss-radius-14)",
  background: "var(--ss-color-fill)",
};
const TAB: CSSProperties = {
  flex: "var(--ss-phone-segmented-option-flex)",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "var(--ss-space-6)",
  height: "var(--ss-phone-segmented-option-height)",
  borderRadius: "var(--ss-phone-segmented-option-border-radius)",
  fontSize: "var(--ss-phone-segmented-option-font-size)",
  fontWeight: "var(--ss-phone-segmented-option-font-weight)",
  textDecoration: "none",
  background: "none",
  color: "var(--ss-phone-segmented-option-color)",
};
const TAB_OPEN: CSSProperties = {
  ...TAB,
  background: "var(--ss-phone-segmented-option-selected-background)",
  color: "var(--ss-color-ink)",
  boxShadow: "var(--ss-phone-segmented-option-selected-box-shadow)",
};
const TAB_COUNT: CSSProperties = {
  fontWeight: "var(--ss-type-phone-option-title-weight)",
  opacity: 0.7,
};
const HEADING: CSSProperties = {
  display: "flex",
  alignItems: "flex-end",
  justifyContent: "space-between",
  gap: "var(--ss-space-12)",
};
const WAITING: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  fontWeight: "var(--ss-type-phone-option-title-weight)",
  color: "var(--ss-color-muted)",
  paddingBottom: "var(--ss-space-4)",
};

/** The three tabs of "Your calls": links, the open one `aria-current="page"`, each with the count the server gave. */
export function CallsTabs({
  chrome,
  tab,
  onOpen,
}: {
  chrome: CallsChrome;
  tab: CallsTab;
  onOpen?: OpenLink;
}) {
  const tabs = [
    {
      id: "to_call",
      label: t("entrepreneur.calls-frame.tabs.toCall"),
      count: chrome.counts.toCall,
      href: CALLS_PATHS.toCall,
    },
    {
      id: "call_backs",
      label: t("entrepreneur.calls-frame.tabs.callBacks"),
      count: chrome.counts.callBacks,
      href: CALLS_PATHS.callBacks,
    },
    {
      id: "done",
      label: t("entrepreneur.calls-frame.tabs.done"),
      count: chrome.counts.done,
      href: CALLS_PATHS.done,
    },
  ] as const;
  return (
    <nav style={TABS} aria-label={t("entrepreneur.calls-frame.tabsLabel")}>
      {tabs.map((item) => (
        <a
          key={item.id}
          href={item.href}
          style={item.id === tab ? TAB_OPEN : TAB}
          aria-current={item.id === tab ? "page" : undefined}
          onClick={(event) => {
            // A modified click belongs to the browser (open in a new tab): it is not reported and not stopped.
            if (isPlainLeftClick(event)) onOpen?.(item.href, event);
          }}
        >
          {item.label}
          <span style={TAB_COUNT}>{item.count}</span>
        </a>
      ))}
    </nav>
  );
}

export type CallsFrameProps = {
  chrome: CallsChrome;
  /** The open tab. Without it the frame draws a heading row instead of the tabs (the paused and trial screens). */
  tab?: CallsTab;
  /** With no tabs: how many businesses are waiting, shown at the right of the heading ("2 waiting"). */
  waiting?: number;
  onOpen?: OpenLink;
  children: ReactNode;
};

const NAV_IDS = ["calls", "clients", "earnings", "guide"] as const;

/**
 * The frame every calls screen sits in: the top bar (help, alerts and account, or the person's name), "Your calls" with
 * its tabs or its waiting count, and the tab bar with Calls open.
 */
export function CallsFrame({
  chrome,
  tab,
  waiting,
  onOpen,
  children,
}: CallsFrameProps) {
  const top = chrome.top;
  const hrefs: Record<(typeof NAV_IDS)[number], string> = {
    calls: CALLS_PATHS.toCall,
    clients: CALLS_PATHS.clients,
    earnings: CALLS_PATHS.earnings,
    guide: CALLS_PATHS.guide,
  };
  return (
    <PhoneShell
      topBar={
        top.kind === "actions" ? (
          <PhoneTopBar
            end={
              <TopBarActions
                helpHref={CALLS_PATHS.help}
                alertsHref={CALLS_PATHS.alerts}
                accountHref={CALLS_PATHS.account}
                unread={top.unread}
                initials={top.initials}
                onHelp={(event) => onOpen?.(CALLS_PATHS.help, event)}
                onAlerts={(event) => onOpen?.(CALLS_PATHS.alerts, event)}
                onAccount={(event) => onOpen?.(CALLS_PATHS.account, event)}
              />
            }
          />
        ) : (
          <PhoneTopBar meta={top.name} />
        )
      }
      tabBar={
        <TabBar
          items={[
            {
              id: "calls",
              label: t("entrepreneur.calls-frame.nav.calls"),
              icon: "phone",
              href: hrefs.calls,
            },
            {
              id: "clients",
              label: t("entrepreneur.calls-frame.nav.clients"),
              icon: "users",
              href: hrefs.clients,
            },
            {
              id: "earnings",
              label: t("entrepreneur.calls-frame.nav.earnings"),
              icon: "card",
              href: hrefs.earnings,
            },
            {
              id: "guide",
              label: t("entrepreneur.calls-frame.nav.guide"),
              icon: "book",
              href: hrefs.guide,
            },
          ]}
          active="calls"
          onNavigate={(id, event) =>
            onOpen?.(hrefs[id as (typeof NAV_IDS)[number]], event)
          }
        />
      }
    >
      {tab !== undefined ? (
        <>
          <PageTitle surface="phone">
            {t("entrepreneur.calls-frame.title")}
          </PageTitle>
          <CallsTabs chrome={chrome} tab={tab} onOpen={onOpen} />
        </>
      ) : (
        <div style={HEADING}>
          <PageTitle surface="phone">
            {t("entrepreneur.calls-frame.title")}
          </PageTitle>
          {waiting === undefined ? null : (
            <span style={WAITING}>
              {t("entrepreneur.calls-frame.waiting", { count: waiting })}
            </span>
          )}
        </div>
      )}
      {children}
    </PhoneShell>
  );
}
