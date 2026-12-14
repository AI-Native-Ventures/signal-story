import { t } from "@signal-story/i18n";
import {
  Button,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  VisuallyHidden,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import type { DetailTopic, DetailsVm } from "./Details.vm.ts";
import { PlanTabBar, type PlanTab } from "./PlanTabBar.tsx";
import { CAPTION, LEDE_SMALL, ROW_TITLE, TITLE_BLOCK_6 } from "./phoneText.ts";

/** Where the back arrow goes: the home screen. */
const BACK_HREF = "/home";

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
const ROW_LAST: CSSProperties = { ...ROW, borderBottom: "none" };
const TEXT: CSSProperties = {
  flex: 1,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
};

export type DetailsScreenProps = {
  vm: DetailsVm;
  /**
   * Edit was pressed on one detail. The app sends a change request that names the topic (gap G5): nothing is edited on
   * this screen.
   */
  onEdit?: (topic: DetailTopic) => void;
  /** The back arrow calls this on a click. The router navigates (and prevents the page load) here. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
  /** A tab of the bar. */
  onTab?: (tab: PlanTab, event: MouseEvent<HTMLElement>) => void;
};

/** client/Details: what the website and posts say about the business, each with an Edit that asks for a change. */
export function DetailsScreen({
  vm,
  onEdit,
  onBack,
  onTab,
}: DetailsScreenProps) {
  const rows: { topic: DetailTopic; value: string }[] = [
    { topic: "name", value: vm.name },
    { topic: "hours", value: vm.hours },
    { topic: "address", value: vm.address },
    { topic: "phone", value: vm.phone },
  ];
  if (vm.menuItems !== undefined) {
    rows.push({
      topic: "menu",
      value:
        vm.menuItems === 1
          ? t("client.details.items.one", { count: vm.menuItems })
          : t("client.details.items.many", { count: vm.menuItems }),
    });
  }
  rows.push({ topic: "about", value: vm.about });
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
      <div style={TITLE_BLOCK_6}>
        <PageTitle surface="phone">{t("client.details.title")}</PageTitle>
        <p style={LEDE_SMALL}>{t("client.details.lede")}</p>
      </div>
      <ul style={LIST}>
        {rows.map((row, index) => {
          const label = t(`client.details.labels.${row.topic}`);
          return (
            <li
              key={row.topic}
              style={index === rows.length - 1 ? ROW_LAST : ROW}
            >
              <span style={TEXT}>
                <span style={CAPTION}>{label}</span>
                <span style={ROW_TITLE}>{row.value}</span>
              </span>
              <Button
                size="phone-44"
                variant="secondary"
                onClick={() => onEdit?.(row.topic)}
              >
                {t("client.details.edit")}
                <VisuallyHidden> {label}</VisuallyHidden>
              </Button>
            </li>
          );
        })}
      </ul>
    </PhoneShell>
  );
}
