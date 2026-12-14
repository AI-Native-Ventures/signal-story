import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Badge,
  type BadgeTone,
  Button,
  Card,
  DropdownTrigger,
  isPlainLeftClick,
  Lane,
  type LaneDot,
  Notice,
  PageTitle,
  Panel,
  ProgressBar,
  QueueCard,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent, ReactNode } from "react";
import type {
  OutreachBucket,
  OutreachBucketKey,
  OutreachCard,
  OutreachCardStatus,
  OutreachNumber,
  OutreachVm,
} from "./Outreach.vm.ts";

// admin/Outreach: the day's sending desk. Everything is a library component except three arrangements only this
// board draws: the header row, the figures inside the dark "Today" card, and the wrapping rows of numbers and lanes.
// They are built from tokens and the board's literal layout sizes.
// Scanned by tools/pixel/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type OutreachScreenProps = {
  vm: OutreachVm;
  onPause?: () => void;
  onResume?: () => void;
  onCheckList?: () => void;
  /** Open a bucket's full list ("29 more"). */
  onOpenBucket?: (key: OutreachBucketKey) => void;
  /** Open one business. */
  onOpenLead?: (id: string) => void;
  /** Open the campaign picker (the "All campaigns" dropdown). */
  onOpenCampaigns?: () => void;
};

const HEADER: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const ACTIONS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-10)",
};
const ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-12)",
};
const LANES: CSSProperties = { ...ROW, alignItems: "flex-start" };
const NUMBER_SLOT: CSSProperties = {
  flex: "1 1 260px",
  minWidth: 0,
  display: "flex",
};
// The board sizes each lane 178 wide plus its 12 padding either side (content-box), so six do not fit on a row and the
// last one wraps full width. The library lane is border-box, so the slot is that 202 in all.
const LANE_SLOT: CSSProperties = {
  flex: "1 1 202px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
};

// The dark card's own text: the board sets it at 13, 34 and 24, with the faint grey for captions.
const TODAY_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-chip-size)",
  fontWeight: "var(--ss-type-admin-chip-weight)",
  color: "var(--ss-color-faint)",
};
const TODAY_TOTAL: CSSProperties = {
  fontSize: "var(--ss-type-day-total-size)",
  lineHeight: "var(--ss-type-day-total-line-height)",
  fontWeight: "var(--ss-type-day-total-weight)",
};
const TODAY_TOTAL_NOTE: CSSProperties = {
  fontSize: "var(--ss-type-phone-option-title-size)",
  fontWeight: "var(--ss-type-phone-option-title-weight)",
  color: "var(--ss-color-faint)",
};
const FIGURE_VALUE: CSSProperties = {
  fontSize: "var(--ss-type-day-figure-size)",
  lineHeight: "var(--ss-type-day-figure-line-height)",
  fontWeight: "var(--ss-type-day-figure-weight)",
};
const FIGURE_CAPTION: CSSProperties = {
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-faint)",
};
const NUMBER_TITLE: CSSProperties = {
  fontSize: "var(--ss-type-admin-emphasis-size)",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const NUMBER_NAME: CSSProperties = {
  fontWeight: "var(--ss-type-helper-weight)",
  color: "var(--ss-color-muted)",
};
const NUMBER_NOTE: CSSProperties = {
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};

const LANE_DOT: Record<OutreachBucketKey, LaneDot> = {
  next: "neutral",
  sent: "info",
  replied: "person",
  buildIt: "success",
  ignored: "accent",
  noThanks: "danger",
};

const STATUS_TONE: Record<OutreachCardStatus, BadgeTone> = {
  read: "neutral",
  delivered: "neutral",
  answered: "info",
  previewBuilding: "success",
};

/**
 * A link click the screen handles itself; a Cmd or Ctrl click is left to the browser. With no callback wired there is no
 * handler at all, so the link still goes to its href and a missing wire is not hidden behind a dead click.
 */
function handle(action: (() => void) | undefined) {
  if (!action) return undefined;
  return (event: MouseEvent<HTMLElement>) => {
    if (!isPlainLeftClick(event)) return;
    event.preventDefault();
    action();
  };
}

function Figure({ value, caption }: { value: ReactNode; caption: string }) {
  return (
    <div style={{ display: "flex", flexDirection: "column" }}>
      <span style={FIGURE_VALUE}>{value}</span>
      <span style={FIGURE_CAPTION}>{caption}</span>
    </div>
  );
}

function Today({ today }: { today: OutreachVm["today"] }) {
  return (
    <Card variant="dark">
      <div
        style={{
          flex: "1 1 220px",
          display: "flex",
          flexDirection: "column",
          gap: "var(--ss-space-4)",
        }}
      >
        <span style={TODAY_LABEL}>{t("outreach.today.label")}</span>
        <span style={TODAY_TOTAL}>
          {today.sent}{" "}
          <span style={TODAY_TOTAL_NOTE}>
            {t("outreach.today.sent", { cap: today.cap })}
          </span>
        </span>
      </div>
      <div
        style={{
          flex: "3 1 420px",
          display: "flex",
          flexWrap: "wrap",
          gap: "var(--ss-space-28)",
        }}
      >
        <Figure value={today.replied} caption={t("outreach.today.replied")} />
        <Figure value={today.buildIt} caption={t("outreach.today.buildIt")} />
        <Figure
          value={`${today.buildItPercent}%`}
          caption={t("outreach.today.buildItRate")}
        />
        <Figure value={today.noThanks} caption={t("outreach.today.noThanks")} />
        <Figure
          value={t("outreach.qualityGreen")}
          caption={t("outreach.today.quality")}
        />
      </div>
    </Card>
  );
}

function SendingNumber({ item }: { item: OutreachNumber }) {
  const progress = t("outreach.number.progress", {
    sent: item.sent,
    cap: item.cap,
  });
  return (
    <div style={NUMBER_SLOT}>
      <Panel surface="admin" tone="outlined" gap={8} fill>
        <div
          style={{
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            gap: "var(--ss-space-8)",
          }}
        >
          <span style={NUMBER_TITLE}>
            {t("outreach.number.label", { number: item.number })}{" "}
            <span style={NUMBER_NAME}>{item.name}</span>
          </span>
          {item.state === "capReached" ? (
            <Badge tone="info">{t("outreach.number.capReached")}</Badge>
          ) : (
            <Badge tone="neutral">
              {t("outreach.number.startsAt", { time: item.startsAt ?? "" })}
            </Badge>
          )}
        </div>
        <ProgressBar value={item.sent} max={item.cap} label={progress} />
        <span style={NUMBER_NOTE}>{progress}</span>
      </Panel>
    </div>
  );
}

function CardFooter({ card }: { card: OutreachCard }) {
  return (
    <>
      <span>{card.when}</span>
      {card.status ? (
        <Badge tone={STATUS_TONE[card.status]}>
          {t(`outreach.status.${card.status}`)}
        </Badge>
      ) : card.person ? (
        <Badge tone="neutral">{card.person}</Badge>
      ) : null}
    </>
  );
}

function Bucket({
  bucket,
  onOpenBucket,
  onOpenLead,
}: {
  bucket: OutreachBucket;
  onOpenBucket?: (key: OutreachBucketKey) => void;
  onOpenLead?: (id: string) => void;
}) {
  const hidden = bucket.count - bucket.cards.length;
  return (
    <div style={LANE_SLOT}>
      <Lane
        title={t(`outreach.bucket.${bucket.key}`)}
        count={bucket.count}
        dot={LANE_DOT[bucket.key]}
        more={
          hidden > 0
            ? {
                label: t("outreach.more", { count: hidden }),
                href: `#outreach/${bucket.key}`,
                onClick: handle(
                  onOpenBucket && (() => onOpenBucket(bucket.key)),
                ),
              }
            : undefined
        }
      >
        {bucket.cards.map((card) => (
          <QueueCard
            key={card.id}
            href={`#lead/${card.id}`}
            onClick={handle(onOpenLead && (() => onOpenLead(card.id)))}
            title={card.name}
            subtitle={card.line}
            footer={<CardFooter card={card} />}
          />
        ))}
      </Lane>
    </div>
  );
}

/** The Outreach desk: today's numbers, the two sending numbers and the six buckets a business moves through. */
export function OutreachScreen({
  vm,
  onPause,
  onResume,
  onCheckList,
  onOpenBucket,
  onOpenLead,
  onOpenCampaigns,
}: OutreachScreenProps) {
  return (
    <AdminShell
      nav={<AdminNav active="outreach" counts={{ needs: vm.needsAPerson }} />}
    >
      <div style={HEADER}>
        <PageTitle surface="admin">{t("outreach.title")}</PageTitle>
        <div style={ACTIONS}>
          <DropdownTrigger onClick={() => onOpenCampaigns?.()}>
            {t("outreach.allCampaigns")}
          </DropdownTrigger>
          <Button size="admin-34" variant="secondary" href="#messages">
            {t("outreach.messages")}
          </Button>
          <Button size="admin-34" variant="secondary" href="#stop-list">
            {t("outreach.stopList")}
          </Button>
          {vm.paused ? (
            <Button size="admin-34" variant="secondary" onClick={onResume}>
              {t("outreach.resume")}
            </Button>
          ) : (
            <Button size="admin-34" variant="secondary" onClick={onPause}>
              {t("outreach.pause")}
            </Button>
          )}
          <Button size="admin-40" onClick={onCheckList}>
            {t("outreach.checkList")}
          </Button>
        </div>
      </div>
      {vm.paused ? (
        <Notice surface="admin" tone="attention">
          {t("outreach.paused")}
        </Notice>
      ) : null}
      <Today today={vm.today} />
      <div style={ROW}>
        {vm.numbers.map((item) => (
          <SendingNumber key={item.number} item={item} />
        ))}
      </div>
      <div style={LANES}>
        {vm.buckets.map((bucket) => (
          <Bucket
            key={bucket.key}
            bucket={bucket}
            onOpenBucket={onOpenBucket}
            onOpenLead={onOpenLead}
          />
        ))}
      </div>
    </AdminShell>
  );
}
