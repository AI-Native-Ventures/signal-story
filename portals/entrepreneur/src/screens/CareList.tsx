import { t } from "@signal-story/i18n";
import { Badge, CardLink, PageTitle, PhoneShell } from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import type { CareListVm, CareRowVm } from "./CareList.vm.ts";
import { ClientTabs, type ClientTab } from "./ClientTabs.tsx";
import {
  TEAM_PATHS,
  TeamTabBar,
  TeamTopBar,
  type TeamNavigate,
} from "./TeamFrame.tsx";
import { DetailPanel, type DetailRow } from "./TeamParts.tsx";
import { formatDayShort } from "./formatDay.ts";
import { formatRand } from "./formatRand.ts";

// The library card sets 10 between its lines; this board draws 8, so the lines sit in one body of their own.
const CARD_BODY: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
};
const HEAD: CSSProperties = {
  display: "flex",
  justifyContent: "space-between",
  alignItems: "baseline",
  gap: "var(--ss-space-10)",
};
const NAME: CSSProperties = {
  lineHeight: "normal",
  fontSize: "var(--ss-type-phone-strong-size)",
  fontWeight: "var(--ss-type-phone-strong-weight)",
};
const SIDE: CSSProperties = {
  lineHeight: "normal",
  fontSize: "var(--ss-type-helper-size)",
  fontWeight: "var(--ss-type-phone-body-weight)",
  color: "var(--ss-color-muted)",
};
const QUESTION: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
};
const BADGE_ROW: CSSProperties = { display: "flex" };
const COVER_LINE: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  color: "var(--ss-color-muted)",
};

/** "3 hours" beside a waiting question: the hours since it was asked. */
function agoText(hoursAgo: number): string {
  return hoursAgo === 1
    ? t("entrepreneur.care-list.agoOne", { hours: hoursAgo })
    : t("entrepreneur.care-list.ago", { hours: hoursAgo });
}

/** The cover line: what a day pays and what she has earned so far, from the server's cents. */
export function coverText(cover: NonNullable<CareRowVm["cover"]>): string {
  const values = {
    perDay: formatRand(cover.perDayCents),
    days: cover.daysSoFar,
    soFar: formatRand(cover.soFarCents),
  };
  return cover.daysSoFar === 1
    ? t("entrepreneur.care-list.coverOne", values)
    : t("entrepreneur.care-list.cover", values);
}

export type CareListScreenProps = {
  vm: CareListVm;
  onTab?: (tab: ClientTab) => void;
  onNavigate?: TeamNavigate;
};

/** entrepreneur/CareList: the clients she looks after (and covers), with a waiting question marked. */
export function CareListScreen({ vm, onTab, onNavigate }: CareListScreenProps) {
  const go = (path: string) => (event: MouseEvent<HTMLElement>) =>
    onNavigate?.(path, event);
  const rows: DetailRow[] = [
    ...(vm.earns === null
      ? []
      : [
          {
            id: "you-earn-row",
            label: t("entrepreneur.care-list.earnsFor", {
              name: vm.earns.name,
            }),
            value: t("entrepreneur.care-list.perMonth", {
              amount: formatRand(vm.earns.monthlyCents),
            }),
            strong: true,
          },
        ]),
    {
      id: "room",
      label: t("entrepreneur.care-list.room"),
      value:
        vm.room === 1
          ? t("entrepreneur.care-list.roomOne", { count: vm.room })
          : t("entrepreneur.care-list.roomMore", { count: vm.room }),
    },
    {
      id: "answer",
      label: t("entrepreneur.care-list.answer"),
      value: t("entrepreneur.care-list.answerHours", {
        hours: vm.answerWithinHours,
      }),
    },
  ];
  return (
    <PhoneShell
      topBar={<TeamTopBar frame={vm.frame} onNavigate={onNavigate} />}
      tabBar={<TeamTabBar active="clients" onNavigate={onNavigate} />}
    >
      <PageTitle surface="phone">{t("entrepreneur.care-list.title")}</PageTitle>
      <ClientTabs active="care" counts={vm.counts} onTab={onTab} />
      {vm.rows.map((row) => {
        // Her own client opens the client page; a client she only covers opens the chat.
        const path =
          row.cover === null
            ? `${TEAM_PATHS.clients}/${row.id}`
            : `${TEAM_PATHS.chat}/${row.id}`;
        return (
          <CardLink
            key={row.id}
            surface="phone"
            href={path}
            selected={row.waiting !== null}
            onClick={go(path)}
          >
            <span style={CARD_BODY}>
              <span style={HEAD}>
                <span style={NAME}>{row.name}</span>
                <span style={SIDE}>
                  {row.waiting === null
                    ? t("entrepreneur.care-list.noQuestions")
                    : agoText(row.waiting.hoursAgo)}
                </span>
              </span>
              {row.waiting === null ? null : (
                <>
                  <span style={QUESTION}>{row.waiting.text}</span>
                  <span style={BADGE_ROW}>
                    <Badge tone="attention" onWhite>
                      {row.waiting.count === 1
                        ? t("entrepreneur.care-list.waitingOne", {
                            count: row.waiting.count,
                          })
                        : t("entrepreneur.care-list.waiting", {
                            count: row.waiting.count,
                          })}
                    </Badge>
                  </span>
                </>
              )}
              {row.cover === null ? null : (
                <>
                  <span style={BADGE_ROW}>
                    <Badge tone="neutral">
                      {t("entrepreneur.care-list.covering", {
                        name: row.cover.forName,
                        day: formatDayShort(row.cover.until),
                      })}
                    </Badge>
                  </span>
                  <span style={COVER_LINE}>{coverText(row.cover)}</span>
                </>
              )}
            </span>
          </CardLink>
        );
      })}
      <DetailPanel rows={rows} />
    </PhoneShell>
  );
}
