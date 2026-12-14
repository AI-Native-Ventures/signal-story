import { t } from "@signal-story/i18n";
import {
  Button,
  CheckBadge,
  PageTitle,
  PhoneShell,
  StepMarker,
  StickyFooter,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent, ReactNode } from "react";
import type { QuerySentVm } from "./QuerySent.vm.ts";
import { TEAM_PATHS, TeamTopBar, type TeamNavigate } from "./TeamFrame.tsx";
import { DetailPanel, Lede } from "./TeamParts.tsx";
import { formatDay } from "./formatDay.ts";

const COLUMN: CSSProperties = { display: "flex", flexDirection: "column" };
const STEPS: CSSProperties = {
  ...COLUMN,
  gap: "var(--ss-space-18)",
  margin: 0,
  padding: 0,
  listStyle: "none",
};
const ITEM: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-14)",
};
const ITEM_TEXT: CSSProperties = { ...COLUMN, flex: 1 };
const ITEM_TITLE: CSSProperties = {
  fontSize: "var(--ss-type-phone-item-title-size)",
  lineHeight: "var(--ss-type-phone-item-title-line-height)",
  color: "var(--ss-color-ink)",
};
const ITEM_CAPTION: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  color: "var(--ss-color-muted)",
};
const DONE_MARK: CSSProperties = {
  display: "flex",
  margin: "0 var(--ss-space-2)",
};

function Item({
  mark,
  title,
  caption,
  strong,
}: {
  mark: ReactNode;
  title: string;
  caption: string;
  strong: boolean;
}) {
  const weight = strong
    ? "var(--ss-type-phone-item-title-weight)"
    : "var(--ss-type-channel-item-weight)";
  return (
    <li style={ITEM}>
      {mark}
      <span style={ITEM_TEXT}>
        <span
          style={{
            ...ITEM_TITLE,
            fontWeight: weight,
          }}
        >
          {title}
        </span>
        <span style={ITEM_CAPTION}>{caption}</span>
      </span>
    </li>
  );
}

export type QuerySentScreenProps = {
  vm: QuerySentVm;
  onNavigate?: TeamNavigate;
};

/** entrepreneur/QuerySent: "We have your question", the three steps that follow, what is on record now. */
export function QuerySentScreen({ vm, onNavigate }: QuerySentScreenProps) {
  const go = (path: string) => (event: MouseEvent<HTMLElement>) =>
    onNavigate?.(path, event);
  return (
    <PhoneShell
      topBar={
        <TeamTopBar
          frame={vm.frame}
          backHref={TEAM_PATHS.clients}
          onNavigate={onNavigate}
        />
      }
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            href={TEAM_PATHS.clients}
            onClick={go(TEAM_PATHS.clients)}
          >
            {t("entrepreneur.query-sent.back")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={{ ...COLUMN, gap: "var(--ss-space-12)" }}>
        <CheckBadge size={64} decorative />
        <PageTitle surface="phone">
          {t("entrepreneur.query-sent.title")}
        </PageTitle>
        <Lede large>
          {t("entrepreneur.query-sent.lede", {
            name: vm.businessName,
            step: t(`entrepreneur.query-sent.stepName.${vm.step}`),
          })}
        </Lede>
      </div>
      <ol style={STEPS}>
        <Item
          strong
          mark={
            <span style={DONE_MARK}>
              <StepMarker state="done" />
            </span>
          }
          title={t("entrepreneur.query-sent.sent")}
          caption={t("entrepreneur.query-sent.today")}
        />
        <Item
          strong
          mark={<StepMarker state="current" n={2} />}
          title={t("entrepreneur.query-sent.check")}
          caption={t("entrepreneur.query-sent.within", {
            days: vm.answerWithinDays,
          })}
        />
        <Item
          strong={false}
          mark={<StepMarker state="todo" n={3} />}
          title={t("entrepreneur.query-sent.answer")}
          caption={t("entrepreneur.query-sent.answerNote")}
        />
      </ol>
      <DetailPanel
        rows={[
          {
            id: "record",
            label: t("entrepreneur.query-sent.record"),
            value: t(
              `entrepreneur.query-sent.holder.${vm.onRecord === "nobody" ? "nobody" : vm.step}`,
            ),
          },
          ...(vm.evidence === null
            ? []
            : [
                {
                  id: "call",
                  label: t("entrepreneur.query-sent.call"),
                  value: t("entrepreneur.query-sent.callValue", {
                    day: formatDay(vm.evidence.on),
                    minutes: vm.evidence.minutes,
                  }),
                },
              ]),
        ]}
      />
    </PhoneShell>
  );
}
