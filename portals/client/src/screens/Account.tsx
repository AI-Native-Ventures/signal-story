import { t } from "@signal-story/i18n";
import {
  ListRow,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  navigateClick,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import type { AccountVm, NoticeTopic } from "./Account.vm.ts";
import { PlanTabBar, type PlanTab } from "./PlanTabBar.tsx";
import { PARAGRAPH } from "./phoneText.ts";

/** The pages a row on this screen goes to. The router passes its own navigation in `onNavigate`; without it they are plain links. */
export type AccountTarget = "people" | "notices" | "language" | "terms";

const HREFS: Record<AccountTarget, string> = {
  people: "/people",
  notices: "/notices",
  language: "/language",
  terms: "/terms",
};
/** Where the back arrow goes: the plan page. */
const BACK_HREF = "/billing";

const TITLE: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 4,
};
const LEDE: CSSProperties = { ...PARAGRAPH, color: "var(--ss-color-muted)" };
const LIST: CSSProperties = { display: "flex", flexDirection: "column" };
const TOPICS: readonly NoticeTopic[] = [
  "messages",
  "posts",
  "payments",
  "changes",
];

export type AccountScreenProps = {
  vm: AccountVm;
  /** A row was pressed. The router navigates (and prevents the page load) here. */
  onNavigate?: (target: AccountTarget, event: MouseEvent<HTMLElement>) => void;
  /** The back arrow calls this on a click. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
  /** A tab of the bar. */
  onTab?: (tab: PlanTab, event: MouseEvent<HTMLElement>) => void;
};

/** client/Account: who the account is for, and the four places to change how it works. */
export function AccountScreen({
  vm,
  onNavigate,
  onBack,
  onTab,
}: AccountScreenProps) {
  const go = (target: AccountTarget) => navigateClick(target, onNavigate);
  const on = TOPICS.filter((topic) => vm.notices[topic]).map((topic) =>
    t(`client.account.notices.topics.${topic}`),
  );
  const noticesLine =
    on.length === 0
      ? t("client.account.notices.off")
      : t("client.account.notices.on", {
          list: [on.slice(0, -1).join(", "), on[on.length - 1]]
            .filter((part) => part !== "")
            .join(t("client.account.notices.and")),
        });
  const peopleLine = (() => {
    if (vm.otherPeople <= 0) return t("client.account.who.justYou");
    if (vm.otherPeople === 1) return t("client.account.who.one");
    return t("client.account.who.many", { count: vm.otherPeople });
  })();
  const languageLine =
    vm.language === "fr"
      ? t("client.account.language.fr")
      : t("client.account.language.en");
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
      <div style={TITLE}>
        <PageTitle surface="phone">{t("client.account.title")}</PageTitle>
        <p style={LEDE}>{`${vm.businessName}, ${vm.phone}`}</p>
      </div>
      <div style={LIST}>
        <ListRow
          icon="phone"
          caption={peopleLine}
          href={HREFS.people}
          onClick={go("people")}
        >
          {t("client.account.who.title")}
        </ListRow>
        <ListRow
          icon="message"
          caption={noticesLine}
          href={HREFS.notices}
          onClick={go("notices")}
        >
          {t("client.account.notices.title")}
        </ListRow>
        <ListRow
          icon="globe"
          caption={languageLine}
          href={HREFS.language}
          onClick={go("language")}
        >
          {t("client.account.language.title")}
        </ListRow>
        <ListRow
          icon="file-text"
          caption={t("client.account.terms.caption")}
          href={HREFS.terms}
          onClick={go("terms")}
          ruled={false}
        >
          {t("client.account.terms.title")}
        </ListRow>
      </div>
    </PhoneShell>
  );
}
