import { t } from "@signal-story/i18n";
import { Button, ListRow, PhoneShell } from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import type { ClientCareVm } from "./ClientCare.vm.ts";
import {
  TEAM_PATHS,
  TeamTabBar,
  TeamTopBar,
  type TeamNavigate,
} from "./TeamFrame.tsx";
import { DetailPanel, TitleBlock, type DetailRow } from "./TeamParts.tsx";
import { formatDay } from "./formatDay.ts";
import { formatRand } from "./formatRand.ts";

const COLUMN: CSSProperties = { display: "flex", flexDirection: "column" };

const ASKED_CARD: CSSProperties = {
  ...COLUMN,
  gap: "var(--ss-space-10)",
  padding: "var(--ss-space-16)",
  borderRadius: "var(--ss-radius-16)",
  background: "var(--ss-color-info-tint)",
};
const ASKED_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-badge-size)",
  fontWeight: "var(--ss-type-badge-weight)",
  color: "var(--ss-color-info)",
};
const ASKED_TEXT: CSSProperties = {
  fontSize: "var(--ss-type-phone-strong-size)",
  lineHeight: "var(--ss-type-phone-strong-line-height)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
};
const ASKED_ACTIONS: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-8)",
};
const HALF: CSSProperties = { flex: 1, minWidth: 0, display: "flex" };

export type ClientCareScreenProps = {
  vm: ClientCareVm;
  /**
   * "Call her" was tapped. The wiring asks POST /api/ss/team/clients/{businessId}/dial for the number (the only place it
   * is returned) and opens the phone. Called with the business id; this screen never holds the number.
   */
  onCall?: (businessId: string) => void;
  /** "My notes" was tapped. */
  onNotes?: (businessId: string) => void;
  onNavigate?: TeamNavigate;
};

/** entrepreneur/ClientCare: a client she looks after: a waiting question, the plan, offer more, her notes. */
export function ClientCareScreen({
  vm,
  onCall,
  onNotes,
  onNavigate,
}: ClientCareScreenProps) {
  const go = (path: string) => (event: MouseEvent<HTMLElement>) =>
    onNavigate?.(path, event);
  const offerPath = `${TEAM_PATHS.clients}/${vm.id}/offer`;
  const chatPath = `${TEAM_PATHS.chat}/${vm.id}`;
  const rows: DetailRow[] = [
    {
      id: "plan",
      label: t("entrepreneur.client-care.plan"),
      value: t("entrepreneur.client-care.perMonth", {
        amount: formatRand(vm.planCents),
      }),
    },
    ...(vm.supportCents === null
      ? []
      : [
          {
            id: "support",
            label: t("entrepreneur.client-care.support"),
            value: t("entrepreneur.client-care.perMonth", {
              amount: formatRand(vm.supportCents),
            }),
          },
        ]),
    ...(vm.lastPayment === null
      ? []
      : [
          {
            id: "last",
            label: t("entrepreneur.client-care.lastPayment"),
            value: t("entrepreneur.client-care.lastPaymentValue", {
              day: formatDay(vm.lastPayment.on),
            }),
          },
        ]),
    {
      id: "website",
      label: t("entrepreneur.client-care.website"),
      value: t(`entrepreneur.client-care.websiteState.${vm.website}`),
    },
  ];
  return (
    <PhoneShell
      topBar={
        <TeamTopBar
          frame={vm.frame}
          backHref={TEAM_PATHS.clients}
          onNavigate={onNavigate}
        />
      }
      tabBar={<TeamTabBar active="clients" onNavigate={onNavigate} />}
    >
      <TitleBlock
        title={vm.name}
        lede={t("entrepreneur.client-care.lede", {
          trade: vm.trade,
          area: vm.area,
          owner: vm.ownerFirstName,
        })}
      />
      {vm.question === null ? null : (
        <div style={ASKED_CARD}>
          <span style={ASKED_LABEL}>{askedLabel(vm.question.hoursAgo)}</span>
          <span style={ASKED_TEXT}>{vm.question.text}</span>
          <div style={ASKED_ACTIONS}>
            <div style={HALF}>
              <Button
                size="phone-56"
                variant="secondary"
                fullWidth
                onClick={() => onCall?.(vm.id)}
              >
                {t("entrepreneur.client-care.call")}
              </Button>
            </div>
            <div style={HALF}>
              <Button
                size="phone-56"
                variant="primary"
                href={chatPath}
                onClick={go(chatPath)}
              >
                {t("entrepreneur.client-care.reply")}
              </Button>
            </div>
          </div>
        </div>
      )}
      <DetailPanel rows={rows} />
      <div style={COLUMN}>
        <ListRow
          icon="card"
          href={offerPath}
          onClick={go(offerPath)}
          caption={t("entrepreneur.client-care.offerCaption")}
        >
          {t("entrepreneur.client-care.offer")}
        </ListRow>
        <ListRow
          icon="pencil"
          ruled={false}
          onClick={() => onNotes?.(vm.id)}
          caption={
            vm.lastNoteOn === null
              ? undefined
              : t("entrepreneur.client-care.notesLast", {
                  day: formatDay(vm.lastNoteOn),
                })
          }
        >
          {t("entrepreneur.client-care.notes")}
        </ListRow>
      </div>
    </PhoneShell>
  );
}

/** "SHE ASKED, 3 HOURS AGO": the hours since the question, from the server. */
export function askedLabel(hoursAgo: number): string {
  return hoursAgo === 1
    ? t("entrepreneur.client-care.askedOne", { hours: hoursAgo })
    : t("entrepreneur.client-care.asked", { hours: hoursAgo });
}
