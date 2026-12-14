import { t } from "@signal-story/i18n";
import {
  Panel,
  PhoneShell,
  PhoneTopBar,
  PageTitle,
  Switch,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import { PlanTabBar, type PlanTab } from "./PlanTabBar.tsx";
import type { NoticeSwitch, NoticesVm } from "./Notices.vm.ts";
import {
  CAPTION,
  LEDE,
  PARAGRAPH,
  STEP_TITLE,
  TITLE_BLOCK,
} from "./phoneText.ts";

/** Where the back arrow goes: the account page. */
const BACK_HREF = "/account";

const LIST: CSSProperties = {
  margin: 0,
  padding: 0,
  listStyle: "none",
  display: "flex",
  flexDirection: "column",
};
const ROW: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: 12,
  padding: "12px 0",
  borderBottom: "var(--ss-border-hairline)",
};
const ROW_LAST: CSSProperties = {
  ...ROW,
  padding: "14px 0",
  borderBottom: "none",
};
const TEXT: CSSProperties = {
  flex: 1,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
};

const SWITCHES: readonly NoticeSwitch[] = [
  "messages",
  "posts",
  "payments",
  "changes",
  "quiet",
];

export type NoticesScreenProps = {
  vm: NoticesVm;
  /**
   * A switch was pressed: its name and the value it should now have. The screen draws what the view model says, so
   * the app saves the choice and sends the view model back with it.
   */
  onToggle?: (which: NoticeSwitch, on: boolean) => void;
  /** The back arrow calls this on a click. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
  /** A tab of the bar. */
  onTab?: (tab: PlanTab, event: MouseEvent<HTMLElement>) => void;
};

/** client/Notices: which WhatsApp notices the owner gets, and when they stay quiet. */
export function NoticesScreen({
  vm,
  onToggle,
  onBack,
  onTab,
}: NoticesScreenProps) {
  const copy = (which: NoticeSwitch) => {
    if (which === "messages")
      return {
        title: t("client.notices.switches.messages.title"),
        detail: t("client.notices.switches.messages.detail"),
      };
    if (which === "posts")
      return {
        title: t("client.notices.switches.posts.title"),
        detail: t("client.notices.switches.posts.detail"),
      };
    if (which === "payments")
      return {
        title: t("client.notices.switches.payments.title"),
        detail: t("client.notices.switches.payments.detail"),
      };
    if (which === "changes")
      return {
        title: t("client.notices.switches.changes.title"),
        detail: t("client.notices.switches.changes.detail"),
      };
    return {
      title: t("client.notices.switches.quiet.title"),
      detail: t("client.notices.switches.quiet.detail", {
        start: vm.quietFrom,
        end: vm.quietTo,
      }),
    };
  };
  return (
    <PhoneShell
      topBar={
        <PhoneTopBar
          backHref={BACK_HREF}
          onBack={onBack}
          meta={vm.businessName}
        />
      }
      tabBar={<PlanTabBar active="plan" onNavigate={onTab} />}
    >
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">{t("client.notices.title")}</PageTitle>
        <p style={LEDE}>{t("client.notices.lede")}</p>
      </div>
      <ul style={LIST}>
        {SWITCHES.map((which, index) => {
          const { title, detail } = copy(which);
          return (
            <li
              key={which}
              style={index === SWITCHES.length - 1 ? ROW_LAST : ROW}
            >
              <span style={TEXT}>
                <span style={STEP_TITLE}>{title}</span>
                <span style={CAPTION}>{detail}</span>
              </span>
              <Switch
                surface="phone"
                label={title}
                checked={vm.on[which]}
                onChange={(next) => onToggle?.(which, next)}
              />
            </li>
          );
        })}
      </ul>
      <Panel surface="phone">
        <p style={PARAGRAPH}>{t("client.notices.codeNote")}</p>
      </Panel>
    </PhoneShell>
  );
}
