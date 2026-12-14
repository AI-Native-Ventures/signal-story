import { t } from "@signal-story/i18n";
import {
  Badge,
  Button,
  Notice,
  PageTitle,
  Panel,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
  TopBarActions,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import { formatRand } from "./callMoney.ts";
import { SUBTITLE } from "./callStyles.ts";
import { dayLong } from "./callTime.ts";
import { type BriefVm, briefPoints, languageWord } from "./Brief.vm.ts";

// Text has no library component yet, so it takes the type tokens. Each block below is named for the board part it draws.
const HEAD: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  alignItems: "flex-start",
  gap: "var(--ss-space-8)",
};
const FACT: CSSProperties = {
  display: "flex",
  justifyContent: "space-between",
  gap: "var(--ss-space-12)",
  fontSize: "var(--ss-type-phone-body-size)",
  lineHeight: "var(--ss-type-phone-body-line-height)",
};
const FACT_LABEL: CSSProperties = { color: "var(--ss-color-muted)" };
const FACT_VALUE: CSSProperties = {
  fontWeight: "var(--ss-type-phone-option-title-weight)",
  textAlign: "right",
};
const SAY: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-10)",
};
const SECTION_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-badge-size)",
  fontWeight: "var(--ss-type-badge-weight)",
  color: "var(--ss-color-muted)",
  textTransform: "uppercase",
};
const POINTS: CSSProperties = {
  margin: 0,
  padding: 0,
  listStyle: "none",
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
};
const POINT: CSSProperties = {
  display: "flex",
  alignItems: "flex-start",
  gap: "var(--ss-space-12)",
  fontSize: "var(--ss-type-phone-bubble-size)",
  lineHeight: "var(--ss-type-phone-bubble-line-height)",
};
const POINT_NUMBER: CSSProperties = {
  flex: "none",
  fontWeight: "var(--ss-type-phone-strong-weight)",
  color: "var(--ss-color-accent-ink)",
};
const POINT_TEXT: CSSProperties = { flex: 1 };
const EARN_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  fontWeight: "var(--ss-type-phone-option-title-weight)",
  color: "var(--ss-color-success)",
};
const EARN_AMOUNT: CSSProperties = {
  fontSize: "var(--ss-type-phone-strong-size)",
  fontWeight: "var(--ss-type-phone-strong-weight)",
  color: "var(--ss-color-success)",
};
const FOOTER_PAIR: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-8)",
  marginTop: "var(--ss-space-6)",
};
// The two buttons share the row by flex, as the board's do. The board's flex basis is 0 and the browser adds the 1.5px
// border (3 in all) to the link and the border plus the default padding of a button element (15 in all) to the other,
// so the halves are 165 and 177 wide. The bases below give the same widths.
const FOOTER_CELL_LINK: CSSProperties = { flex: "1 1 3px", display: "flex" };
const FOOTER_CELL_BUTTON: CSSProperties = { flex: "1 1 15px", display: "flex" };

export type BriefScreenProps = {
  vm: BriefVm;
  /**
   * Every link to another page (back, alerts, account, the history, the chat) calls this with its address on a click. The
   * router passes its own navigation here and prevents the page load; without it they are plain links.
   */
  onNavigate?: (href: string, event: MouseEvent<HTMLElement>) => void;
  /** The help icon: open the help sheet for this screen. Without it the icon is a link to `?help`. */
  onHelp?: (event: MouseEvent<HTMLElement>) => void;
  /**
   * The tap on the call button. The caller posts /dial (see `createDialControl`) and opens the tel: link; the screen only
   * reports the tap. Resolve when the number is open, reject when it could not be had.
   */
  onCall?: () => void;
  /** The dial post is out: the call button shows its ring and ignores taps. */
  calling?: boolean;
  /** The last dial did not work: the screen says so above the buttons and the next tap tries again. */
  callFailed?: boolean;
  /** "See her preview". */
  onPreview?: () => void;
};

/** entrepreneur/Brief: the tag, the owner's facts, what to say, what she earns, and the three ways to reach her. */
export function BriefScreen({
  vm,
  onNavigate,
  onHelp,
  onCall,
  calling = false,
  callFailed = false,
  onPreview,
}: BriefScreenProps) {
  const go = (href: string) => (event: MouseEvent<HTMLElement>) =>
    onNavigate?.(href, event);
  const points = briefPoints(vm);
  const facts: { id: string; label: string; value: string }[] = [
    {
      id: "owner",
      label: t("entrepreneur.brief.facts.owner"),
      value: vm.ownerName,
    },
    {
      id: "speaks",
      label: t("entrepreneur.brief.facts.speaks"),
      value: languageWord(vm.language, {
        en: t("entrepreneur.brief.languages.en"),
        fr: t("entrepreneur.brief.languages.fr"),
      }),
    },
  ];
  if (vm.saidYesAt !== null)
    facts.push({
      id: "saidYes",
      label: t("entrepreneur.brief.facts.saidYes"),
      value: dayLong(vm.saidYesAt),
    });
  if (vm.previewSentAt !== null)
    facts.push({
      id: "previewSent",
      label: t("entrepreneur.brief.facts.previewSent"),
      value: dayLong(vm.previewSentAt),
    });
  if (vm.bestTime !== null)
    facts.push({
      id: "bestTime",
      label: t("entrepreneur.brief.facts.bestTime"),
      value: vm.bestTime,
    });

  return (
    <PhoneShell
      topBar={
        <PhoneTopBar
          backHref={vm.backHref}
          onBack={go(vm.backHref)}
          wordmark={false}
          end={
            <TopBarActions
              helpHref="?help"
              alertsHref="/alerts"
              accountHref="/me"
              unread={vm.unread}
              initials={vm.initials}
              onHelp={onHelp}
              onAlerts={go("/alerts")}
              onAccount={go("/me")}
            />
          }
        />
      }
      footer={
        <StickyFooter>
          {callFailed ? (
            <Notice tone="danger" surface="phone">
              {t("entrepreneur.brief.callFailed")}
            </Notice>
          ) : null}
          <Button
            size="phone-56"
            variant="primary"
            loading={calling}
            onClick={onCall}
          >
            {vm.phone === null
              ? t("entrepreneur.brief.call")
              : t("entrepreneur.brief.callNumber", { phone: vm.phone })}
          </Button>
          <div style={FOOTER_PAIR}>
            <div style={FOOTER_CELL_LINK}>
              <Button
                size="phone-44"
                variant="secondary"
                fullWidth
                href={vm.chatHref}
                onClick={go(vm.chatHref)}
              >
                {t("entrepreneur.brief.message")}
              </Button>
            </div>
            {vm.previewHref !== null ? (
              <div style={FOOTER_CELL_BUTTON}>
                <Button
                  size="phone-44"
                  variant="secondary"
                  fullWidth
                  onClick={onPreview}
                >
                  {t("entrepreneur.brief.preview")}
                </Button>
              </div>
            ) : null}
          </div>
        </StickyFooter>
      }
    >
      <div style={HEAD}>
        <Badge tone="attention">{vm.tag}</Badge>
        <PageTitle surface="phone">{vm.business}</PageTitle>
        <p style={SUBTITLE}>
          {t("entrepreneur.brief.subtitle", {
            type: vm.businessType,
            area: vm.area,
            used: vm.triesUsed,
            of: vm.triesOf,
          })}
        </p>
      </div>
      <Panel surface="phone" gap={8}>
        {facts.map((fact) => (
          <div key={fact.id} style={FACT}>
            <span style={FACT_LABEL}>{fact.label}</span>
            <span style={FACT_VALUE}>{fact.value}</span>
          </div>
        ))}
      </Panel>
      {points.length > 0 ? (
        <div style={SAY}>
          <span style={SECTION_LABEL}>{t("entrepreneur.brief.whatToSay")}</span>
          <ol style={POINTS}>
            {points.map((point, index) => (
              <li key={point} style={POINT}>
                <span style={POINT_NUMBER}>{index + 1}</span>
                <span style={POINT_TEXT}>{point}</span>
              </li>
            ))}
          </ol>
        </div>
      ) : null}
      <Notice tone="success" surface="phone" layout="row">
        <span style={EARN_LABEL}>{t("entrepreneur.brief.earnLabel")}</span>
        <span style={EARN_AMOUNT}>
          {t("entrepreneur.brief.earnAmount", {
            amount: formatRand(vm.earnCents),
          })}
        </span>
      </Notice>
      <Button
        size="phone-text"
        variant="ghost"
        href={vm.historyHref}
        onClick={go(vm.historyHref)}
      >
        {t("entrepreneur.brief.more")}
      </Button>
    </PhoneShell>
  );
}
