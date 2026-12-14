import { t } from "@signal-story/i18n";
import {
  MonthGrid,
  MonthTile,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  TabBar,
  type TabBarLink,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import { type MonthsVm, monthHref, parseYearMonth } from "./Months.vm.ts";

const TITLE_BLOCK: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 6,
};
const SUB: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  color: "var(--ss-color-muted)",
};
// The board sets this line 14 over 21, which has no type token: the box is 21 high and the 14 over 20 line sits at its top (the same pixel row).
const JOINED: CSSProperties = {
  margin: 0,
  height: 21,
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  color: "var(--ss-color-muted)",
};

const monthWord = (month: number) => t(`client.months.long.${month}`);

/**
 * client/Months: a grid of months per year, newest year first, from the year the owner joined. A month before the join month
 * is dimmed and cannot be opened; a month after the current one is not drawn; the current month is the accent tile.
 */
export function MonthsScreen({ vm }: { vm: MonthsVm }) {
  const now = parseYearMonth(vm.currentMonth);
  const joined = parseYearMonth(vm.joinedMonth);
  const years: number[] = [];
  for (let year = now.year; year >= joined.year; year--) years.push(year);

  const tabs: TabBarLink[] = [
    {
      id: "home",
      label: t("client.months.tabs.home"),
      icon: "home",
      href: "/",
    },
    {
      id: "posts",
      label: t("client.months.tabs.posts"),
      icon: "grid",
      href: "/posts",
    },
    {
      id: "photos",
      label: t("client.months.tabs.photos"),
      icon: "camera",
      href: "/photos",
    },
    {
      id: "plan",
      label: t("client.months.tabs.plan"),
      icon: "card",
      href: "/billing",
    },
  ];

  return (
    <PhoneShell
      topBar={<PhoneTopBar backHref={vm.backHref} meta={vm.business} />}
      tabBar={<TabBar items={tabs} active="posts" />}
    >
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">{t("client.months.title")}</PageTitle>
        <p style={SUB}>{t("client.months.sub")}</p>
      </div>
      {years.map((year) => {
        const last = year === now.year ? now.month : 12;
        const tiles = [];
        for (let month = 1; month <= last; month++) {
          const before =
            year === joined.year ? month < joined.month : year < joined.year;
          tiles.push(
            <MonthTile
              key={month}
              label={t(`client.months.short.${month}`)}
              name={t("client.months.tile", { month: monthWord(month), year })}
              href={monthHref(year, month)}
              selected={year === now.year && month === now.month}
              unavailable={before}
            />,
          );
        }
        return (
          <MonthGrid key={year} year={String(year)}>
            {tiles}
          </MonthGrid>
        );
      })}
      <p style={JOINED}>
        {t("client.months.joined", {
          month: monthWord(joined.month),
          year: joined.year,
        })}
      </p>
    </PhoneShell>
  );
}
