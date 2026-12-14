import { t } from "@signal-story/i18n";
import {
  Badge,
  Button,
  HairlineRow,
  PageTitle,
  Panel,
  PhoneShell,
  PhoneTopBar,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import { IconLabel } from "./IconLabel.tsx";
import { PlanTabBar, type PlanTab } from "./PlanTabBar.tsx";
import type { FriendStatus, ReferVm } from "./Refer.vm.ts";
import { formatRand } from "./money.ts";
import { LABEL, LEDE, PARAGRAPH, ROW_TITLE, TITLE_BLOCK } from "./phoneText.ts";

/** Where the back arrow goes: the home screen. */
const BACK_HREF = "/home";

const LINK: CSSProperties = {
  ...LABEL,
  flex: 1,
  minWidth: 0,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
};
const FRIENDS: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 4,
};
const LIST: CSSProperties = {
  margin: 0,
  padding: 0,
  listStyle: "none",
  display: "flex",
  flexDirection: "column",
};
const NAME: CSSProperties = { ...ROW_TITLE, flex: 1 };

export type ReferScreenProps = {
  vm: ReferVm;
  /** Copy was pressed, with the link to put on the clipboard. */
  onCopy?: (link: string) => void;
  /** Share on WhatsApp was pressed, with the link to share. */
  onShare?: (link: string) => void;
  /** The back arrow calls this on a click. The router navigates (and prevents the page load) here. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
  /** A tab of the bar. */
  onTab?: (tab: PlanTab, event: MouseEvent<HTMLElement>) => void;
};

/** client/Refer: the owner's link to share, the friends who came through it and what they earned. */
export function ReferScreen({
  vm,
  onCopy,
  onShare,
  onBack,
  onTab,
}: ReferScreenProps) {
  const statusOf = (status: FriendStatus, earnedCents: number) => {
    if (status === "earned")
      return t("client.refer.status.earned", {
        amount: formatRand(earnedCents),
      });
    if (status === "preview_ready")
      return t("client.refer.status.previewReady");
    return t("client.refer.status.opened");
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
      tabBar={<PlanTabBar active="home" onNavigate={onTab} />}
    >
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">{t("client.refer.title")}</PageTitle>
        <p style={LEDE}>{t("client.refer.lede")}</p>
      </div>
      <Panel surface="phone" layout="row" gap={10}>
        <span style={LINK}>{vm.link}</span>
        <Button
          size="phone-44"
          variant="secondary"
          onClick={() => onCopy?.(vm.link)}
        >
          {vm.copied ? t("client.refer.copied") : t("client.refer.copy")}
        </Button>
      </Panel>
      <Button
        size="phone-56"
        variant="primary"
        onClick={() => onShare?.(vm.link)}
      >
        <IconLabel icon="share" size={22} gap={10}>
          {t("client.refer.share")}
        </IconLabel>
      </Button>
      <div style={FRIENDS}>
        <span style={LABEL}>{t("client.refer.friends")}</span>
        {vm.friends.length === 0 ? (
          <p style={PARAGRAPH}>{t("client.refer.noFriends")}</p>
        ) : (
          <ul style={LIST}>
            {vm.friends.map((friend) => (
              <HairlineRow as="li" surface="phone" key={friend.id}>
                <span style={NAME}>{friend.name}</span>
                <Badge
                  tone={friend.status === "earned" ? "success" : "neutral"}
                >
                  {statusOf(friend.status, friend.earnedCents)}
                </Badge>
              </HairlineRow>
            ))}
          </ul>
        )}
      </div>
      <Panel surface="phone">
        <p style={PARAGRAPH}>
          {t("client.refer.footer", { amount: formatRand(vm.earnedCents) })}
        </p>
      </Panel>
    </PhoneShell>
  );
}
