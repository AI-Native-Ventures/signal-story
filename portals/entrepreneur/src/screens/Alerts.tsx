import { t } from "@signal-story/i18n";
import {
  Button,
  CheckBadge,
  Dot,
  Icon,
  IconTile,
  Notice,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  TopBarActions,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import {
  type Age,
  type AlertKind,
  type AlertRow,
  type AlertsVm,
  ageOf,
  newestFirst,
  unreadCount,
} from "./Alerts.vm.ts";

// An alert row has no library component yet (a picture, two lines, the age and the unread dot, no chevron), so it is built
// from library parts and the type tokens: the title is the option title role, the line under it the caption role.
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
  gap: "var(--ss-space-12)",
  padding: "var(--ss-space-12) 0",
  textDecoration: "none",
  color: "var(--ss-color-ink)",
  borderBottom: "var(--ss-border-hairline)",
};
// The board draws the last row (the statement) without padding or rule, and in semibold throughout: its line and age
// take the weight of the row instead of the regular weight the other rows give them.
const LAST_ROW: CSSProperties = {
  ...ROW,
  padding: 0,
  borderBottom: "none",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
};
const TEXT: CSSProperties = {
  flex: 1,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
};
const TITLE: CSSProperties = {
  fontSize: "var(--ss-type-phone-option-title-size)",
  lineHeight: "var(--ss-type-phone-option-title-line-height)",
};
const DETAIL: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  color: "var(--ss-color-muted)",
};
const SIDE: CSSProperties = {
  flex: "none",
  display: "flex",
  flexDirection: "column",
  alignItems: "flex-end",
  gap: "var(--ss-space-6)",
};
const AGE: CSSProperties = {
  fontSize: "var(--ss-type-phone-bar-subtitle-size)",
  lineHeight: "normal",
  color: "var(--ss-color-muted)",
};
const EMPTY: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-lede-size)",
  lineHeight: "var(--ss-type-phone-lede-line-height)",
  color: "var(--ss-color-muted)",
};

/** The picture at the start of a row: what the alert is about. */
function Picture({ kind }: { kind: AlertKind }) {
  switch (kind) {
    case "client_paid":
      return <CheckBadge size={28} decorative />;
    case "question":
      return <IconTile size={44} tone="info-tint" icon="message" />;
    case "call_back":
      return (
        <IconTile size={28} tone="accent-tint">
          <Icon name="clock" size={22} />
        </IconTile>
      );
    case "new_calls":
      return <IconTile size={44} icon="phone" />;
    case "payout":
      return <IconTile size={44} icon="bank" />;
  }
}

/** The age of an alert in words: "10 min", "3 hours", "Today", "30 Nov". */
function ageText(age: Age): string {
  switch (age.kind) {
    case "now":
      return t("entrepreneur.alerts.age.now");
    case "minutes":
      return t("entrepreneur.alerts.age.minutes", { n: age.n });
    case "hours":
      return age.n === 1
        ? t("entrepreneur.alerts.age.hourOne")
        : t("entrepreneur.alerts.age.hours", { n: age.n });
    case "today":
      return t("entrepreneur.alerts.age.today");
    case "date":
      return t("entrepreneur.alerts.age.date", {
        day: age.day,
        month: t(`entrepreneur.alerts.month.${age.month}`),
      });
  }
}

export type AlertsScreenProps = {
  vm: AlertsVm;
  /** The switch was tapped: `next` is the value it turns to. The owner saves it and answers with the view model's next state. */
  onNotify?: (next: boolean) => void;
  /** An alert was opened (a plain click). The owner marks it read; the router goes to its link. */
  onOpen?: (row: AlertRow, event: MouseEvent<HTMLElement>) => void;
  /** The back arrow calls this on a click, as in the other screens. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
};

/** entrepreneur/Alerts: newest first, an orange dot on what is unread, and "Also send these on WhatsApp". */
export function AlertsScreen({
  vm,
  onNotify,
  onOpen,
  onBack,
}: AlertsScreenProps) {
  const rows = newestFirst(vm.rows);
  return (
    <PhoneShell
      topBar={
        <PhoneTopBar
          backHref={vm.backHref}
          onBack={onBack}
          wordmark={false}
          end={
            <TopBarActions
              helpHref={vm.helpHref}
              alertsHref={vm.alertsHref}
              accountHref={vm.accountHref}
              unread={unreadCount(rows)}
              initials={vm.initials}
            />
          }
        />
      }
    >
      <PageTitle surface="phone">{t("entrepreneur.alerts.title")}</PageTitle>
      {vm.problem === null ? null : (
        <Notice surface="phone" tone="danger">
          {t("entrepreneur.alerts.problem.save")}
        </Notice>
      )}
      {rows.length === 0 ? (
        <p style={EMPTY}>{t("entrepreneur.alerts.empty")}</p>
      ) : (
        <ul style={LIST}>
          {rows.map((row, index) => {
            const last = index === rows.length - 1;
            return (
              <li key={row.id}>
                <a
                  href={row.href}
                  style={last ? LAST_ROW : ROW}
                  onClick={(event) => onOpen?.(row, event)}
                >
                  <Picture kind={row.kind} />
                  <span style={TEXT}>
                    <span
                      style={{
                        ...TITLE,
                        fontWeight: row.unread
                          ? "var(--ss-type-phone-strong-weight)"
                          : "var(--ss-type-phone-option-title-weight)",
                      }}
                    >
                      {row.title}
                    </span>
                    <span style={DETAIL}>{row.detail}</span>
                  </span>
                  <span style={SIDE}>
                    <span style={AGE}>{ageText(ageOf(row.at, vm.now))}</span>
                    {row.unread ? (
                      <Dot
                        tone="accent"
                        size={9}
                        label={t("entrepreneur.alerts.unread")}
                      />
                    ) : null}
                  </span>
                </a>
              </li>
            );
          })}
        </ul>
      )}
      <Button
        size="phone-text"
        variant="ghost"
        loading={vm.saving}
        onClick={() => onNotify?.(!vm.notifyWhatsapp)}
      >
        {vm.notifyWhatsapp
          ? t("entrepreneur.alerts.whatsappOn")
          : t("entrepreneur.alerts.whatsappOff")}
      </Button>
    </PhoneShell>
  );
}
