import { t } from "@signal-story/i18n";
import {
  HairlineRow,
  PageTitle,
  Panel,
  PhoneShell,
  PhoneTopBar,
  TopBarActions,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import { dayShort } from "./callTime.ts";
import { type BriefMoreVm, sayBack } from "./BriefMore.vm.ts";

// Text has no library component yet, so it takes the type tokens.
const TIMELINE: CSSProperties = { display: "flex", flexDirection: "column" };
const DAY: CSSProperties = {
  flex: "0 0 3.5rem",
  paddingTop: "var(--ss-space-2)",
  fontSize: "var(--ss-type-badge-size)",
  fontWeight: "var(--ss-type-badge-weight)",
  color: "var(--ss-color-muted)",
};
const WHAT: CSSProperties = {
  flex: 1,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
};
// The last line is the day itself: the board draws it 8 high above and below, not the 12 of the rows above it.
const TODAY: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-12)",
  padding: "var(--ss-space-8) 0",
};
const ANSWERS: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
};
const SECTION_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-badge-size)",
  fontWeight: "var(--ss-type-badge-weight)",
  color: "var(--ss-color-muted)",
  textTransform: "uppercase",
};
const ANSWER: CSSProperties = {
  flex: 1,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-4)",
};
const QUOTE: CSSProperties = {
  fontSize: "var(--ss-type-phone-name-size)",
  fontWeight: "var(--ss-type-phone-name-weight)",
};
const REPLY: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  color: "var(--ss-color-muted)",
};

export type BriefMoreScreenProps = {
  vm: BriefMoreVm;
  /** Every link to another page (back, alerts, account) calls this with its address on a click. Without it they are plain links. */
  onNavigate?: (href: string, event: MouseEvent<HTMLElement>) => void;
  /** The help icon: open the help sheet for this screen. Without it the icon is a link to `?help`. */
  onHelp?: (event: MouseEvent<HTMLElement>) => void;
};

/** entrepreneur/BriefMore: the dated history of one business, then what to say back to the three things owners say. */
export function BriefMoreScreen({
  vm,
  onNavigate,
  onHelp,
}: BriefMoreScreenProps) {
  const go = (href: string) => (event: MouseEvent<HTMLElement>) =>
    onNavigate?.(href, event);
  const answers = sayBack(vm);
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
    >
      <PageTitle surface="phone">
        {t("entrepreneur.brief-more.title", { business: vm.business })}
      </PageTitle>
      <div style={TIMELINE}>
        {vm.timeline.map((entry) => (
          <HairlineRow
            key={entry.id}
            surface="phone"
            align="stretch"
            justify="start"
          >
            <span style={DAY}>{dayShort(entry.at)}</span>
            <span style={WHAT}>{entry.text}</span>
          </HairlineRow>
        ))}
        <div style={TODAY}>
          <span style={DAY}>{t("entrepreneur.brief-more.today")}</span>
          <span style={WHAT}>
            {t("entrepreneur.brief-more.yours", {
              used: vm.triesUsed,
              of: vm.triesOf,
            })}
          </span>
        </div>
      </div>
      {answers.length > 0 ? (
        <div style={ANSWERS}>
          <span style={SECTION_LABEL}>
            {t("entrepreneur.brief-more.ifSheSays")}
          </span>
          {answers.map((item) => (
            <Panel key={item.id} surface="phone" tone="outlined">
              <div style={ANSWER}>
                <span style={QUOTE}>
                  {t("entrepreneur.brief-more.quote", { text: item.quote })}
                </span>
                <span style={REPLY}>{item.answer}</span>
              </div>
            </Panel>
          ))}
        </div>
      ) : null}
    </PhoneShell>
  );
}
