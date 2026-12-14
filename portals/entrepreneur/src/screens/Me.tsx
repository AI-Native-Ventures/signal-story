import { t } from "@signal-story/i18n";
import { ListRow, PhoneShell } from "@signal-story/ui";
import type { CSSProperties, MouseEvent, ReactNode } from "react";
import { formatDay, formatMonth } from "./formatDay.ts";
import type { MeVm } from "./Me.vm.ts";
import { TEAM_PATHS, TeamTopBar, type TeamNavigate } from "./TeamFrame.tsx";
import { TitleBlock } from "./TeamParts.tsx";

const COLUMN: CSSProperties = { display: "flex", flexDirection: "column" };

/** The hours caption: her first time of day, joined to the week band ("Mornings, 10 to 20 hours a week"). */
export function hoursCaption(vm: MeVm): string {
  const time = vm.timesOfDay[0];
  const band = t(`entrepreneur.me.hoursSummary.${vm.hoursPerWeek}`);
  return time === undefined
    ? band
    : `${t(`entrepreneur.me.hoursSummary.${time}`)}, ${band}`;
}

export type MeScreenProps = {
  vm: MeVm;
  onNavigate?: TeamNavigate;
};

/** entrepreneur/Me: her account, one row per page she can change, each captioned with what is set now. */
export function MeScreen({ vm, onNavigate }: MeScreenProps) {
  const go = (path: string) => (event: MouseEvent<HTMLElement>) =>
    onNavigate?.(path, event);
  const rows: {
    icon:
      | "file-text"
      | "bank"
      | "camera"
      | "phone"
      | "clock"
      | "message"
      | "pause-circle"
      | "log-out";
    title: string;
    caption?: string;
    path: string;
  }[] = [
    {
      icon: "file-text",
      title: t("entrepreneur.me.agreement"),
      caption:
        vm.agreementSignedOn === null
          ? undefined
          : t("entrepreneur.me.agreementSigned", {
              day: formatDay(vm.agreementSignedOn),
            }),
      path: "/agreement",
    },
    ...(vm.bank === null
      ? []
      : [
          {
            icon: "bank" as const,
            title: t("entrepreneur.me.wherePay"),
            caption: t("entrepreneur.me.wherePayCaption", {
              bank: vm.bank.name,
              last4: vm.bank.last4,
            }),
            path: TEAM_PATHS.bank,
          },
        ]),
    {
      icon: "camera",
      title: t("entrepreneur.me.photo"),
      caption: t("entrepreneur.me.photoCaption"),
      path: `${TEAM_PATHS.account}/photo`,
    },
    {
      icon: "phone",
      title: t("entrepreneur.me.number"),
      caption: vm.number,
      path: `${TEAM_PATHS.account}/number`,
    },
    {
      icon: "clock",
      title: t("entrepreneur.me.hours"),
      caption: hoursCaption(vm),
      path: `${TEAM_PATHS.account}/hours`,
    },
    {
      icon: "message",
      title: t("entrepreneur.me.language"),
      caption: vm.languageName,
      path: `${TEAM_PATHS.account}/language`,
    },
    {
      icon: "pause-circle",
      title: t("entrepreneur.me.break"),
      caption: t("entrepreneur.me.breakCaption"),
      path: `${TEAM_PATHS.account}/break`,
    },
    {
      icon: "log-out",
      title: t("entrepreneur.me.leave"),
      path: `${TEAM_PATHS.account}/leave`,
    },
  ];
  return (
    <PhoneShell
      topBar={
        <TeamTopBar
          frame={vm.frame}
          backHref={TEAM_PATHS.calls}
          onNavigate={onNavigate}
        />
      }
    >
      <TitleBlock
        title={t("entrepreneur.me.title", { name: vm.name })}
        lede={t("entrepreneur.me.signedIn", {
          area: vm.area,
          month: formatMonth(vm.sinceMonth),
        })}
      />
      <div style={COLUMN}>
        {rows.map((row, index) => (
          <ListRow
            key={row.path}
            icon={row.icon}
            href={row.path}
            caption={row.caption as ReactNode}
            ruled={index < rows.length - 1}
            onClick={go(row.path)}
          >
            {row.title}
          </ListRow>
        ))}
      </div>
    </PhoneShell>
  );
}
