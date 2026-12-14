import { t } from "@signal-story/i18n";
import {
  HairlineRow,
  Icon,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  TabBar,
  type TabBarLink,
  Thumb,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import type { AllWeeksVm, WeekRow } from "./AllWeeks.vm.ts";
import { PostsStepper } from "./PostsParts.tsx";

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
const LIST: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  margin: 0,
  padding: 0,
  listStyle: "none",
};
const TEXT: CSSProperties = {
  flex: 1,
  display: "flex",
  flexDirection: "column",
};
const NAME: CSSProperties = {
  fontSize: "var(--ss-type-phone-item-title-size)",
  lineHeight: "var(--ss-type-phone-item-title-line-height)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
};
const NOTE: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  color: "var(--ss-color-muted)",
};
const THUMBS: CSSProperties = { flex: "none", display: "flex", gap: 4 };
const CHEVRON: CSSProperties = {
  flex: "none",
  display: "flex",
  color: "var(--ss-color-muted)",
};
// A week that is not made yet reads in the muted colour. The board gives the last one 14 above and below, 2 more than the others.
const NOT_YET: CSSProperties = { color: "var(--ss-color-muted)" };
const LAST_EXTRA: CSSProperties = { padding: "2px 0" };

/** "This week. 3 posts" / "This week. 1 post" / "3 posts" / "1 post" / the two "Ready" lines. Literal keys, so the scan reads each. */
function noteOf(week: WeekRow): string {
  const count = week.postCount;
  switch (week.kind) {
    case "this":
      return count === 1
        ? t("client.all-weeks.thisWeekOne", { count })
        : t("client.all-weeks.thisWeek", { count });
    case "past":
      return count === 1
        ? t("client.all-weeks.pastOne", { count })
        : t("client.all-weeks.past", { count });
    case "next":
      return t("client.all-weeks.next");
    case "later":
      return t("client.all-weeks.later");
    default:
      throw new Error(`unknown week kind: ${String(week.kind)}`);
  }
}

function WeekRowView({ week, last }: { week: WeekRow; last: boolean }) {
  const name = t("client.all-weeks.week", { number: week.number });
  const made = week.kind === "this" || week.kind === "past";
  if (made && week.href !== null) {
    return (
      <li>
        <HairlineRow surface="phone" as="a" href={week.href} justify="start">
          <span style={TEXT}>
            <span style={NAME}>{name}</span>
            <span style={NOTE}>{noteOf(week)}</span>
          </span>
          <span style={THUMBS}>
            {week.thumbs.slice(0, 3).map((url) => (
              <Thumb key={url} src={url} alt="" size="small" />
            ))}
          </span>
          <span style={CHEVRON}>
            <Icon name="chevron-right" size={20} />
          </span>
        </HairlineRow>
      </li>
    );
  }
  const row = (
    <HairlineRow surface="phone" justify="start" ruled={!last}>
      <span style={TEXT}>
        <span style={{ ...NAME, ...NOT_YET }}>{name}</span>
        <span style={NOTE}>{noteOf(week)}</span>
      </span>
    </HairlineRow>
  );
  return <li style={last ? LAST_EXTRA : undefined}>{row}</li>;
}

/**
 * client/AllWeeks: the weeks of one month, newest made week first. A made week is a link with small pictures of its posts.
 * A week not made yet shows only when it is ready, never its text.
 */
export function AllWeeksScreen({ vm }: { vm: AllWeeksVm }) {
  const tabs: TabBarLink[] = [
    {
      id: "home",
      label: t("client.all-weeks.tabs.home"),
      icon: "home",
      href: "/",
    },
    {
      id: "posts",
      label: t("client.all-weeks.tabs.posts"),
      icon: "grid",
      href: "/posts",
    },
    {
      id: "photos",
      label: t("client.all-weeks.tabs.photos"),
      icon: "camera",
      href: "/photos",
    },
    {
      id: "plan",
      label: t("client.all-weeks.tabs.plan"),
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
        <PageTitle surface="phone">{t("client.all-weeks.title")}</PageTitle>
        <p style={SUB}>{t("client.all-weeks.sub")}</p>
      </div>
      <PostsStepper
        title={vm.monthLabel}
        hint={t("client.all-weeks.stepper.pick")}
        hintHref={vm.monthsHref}
        older={
          vm.olderHref === null
            ? null
            : { href: vm.olderHref, label: t("client.all-weeks.stepper.older") }
        }
        newer={
          vm.newerHref === null
            ? null
            : { href: vm.newerHref, label: t("client.all-weeks.stepper.newer") }
        }
      />
      <ul style={LIST}>
        {vm.weeks.map((week, index) => (
          <WeekRowView
            key={week.id}
            week={week}
            last={index === vm.weeks.length - 1}
          />
        ))}
      </ul>
    </PhoneShell>
  );
}
