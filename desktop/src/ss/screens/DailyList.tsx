import { t } from "@signal-story/i18n";
import {
  Badge,
  Breadcrumb,
  Button,
  Card,
  DropdownTrigger,
  HairlineRow,
  Icon,
  PageTitle,
  ProgressBar,
  StatTile,
  Table,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import type { DailyListRowVm, DailyListVm } from "./DailyList.vm.ts";
import { OutreachFrame, Pager, StatRow, StatSlot } from "./OutreachParts.tsx";

// admin/Batch: the admin reads tomorrow's list and approves it. Everything is a library component; the three page
// arrangements below (title row, two columns, fit cell) have no library component and are built from tokens.

const TITLE_ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const TITLE_LEFT: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "var(--ss-space-12)",
};
const ACTIONS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-10)",
};
const COLUMNS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
  alignItems: "flex-start",
};
const COLUMN: CSSProperties = {
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
// The row's tick is a picture, not a control (the board draws a static box): a business leaves the list only through
// its Remove button. Same box as the library's checked admin Checkbox, which is a button and so cannot be read-only.
const TICK: CSSProperties = {
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  boxSizing: "border-box",
  width: "var(--ss-admin-checkbox-width)",
  height: "var(--ss-admin-checkbox-width)",
  borderRadius: "var(--ss-admin-checkbox-border-radius)",
  background: "var(--ss-admin-checkbox-selected-background)",
  color: "var(--ss-color-surface)",
};
const NAME: CSSProperties = {
  display: "block",
  fontWeight: "var(--ss-type-admin-label-weight)",
};
const KIND: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};
const FIT: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-10)",
};
const SCORE: CSSProperties = {
  width: 28,
  fontSize: "var(--ss-type-media-title-size)",
  fontWeight: "var(--ss-type-media-title-weight)",
};
const FIT_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-chip-size)",
  fontWeight: "var(--ss-type-admin-chip-weight)",
  color: "var(--ss-color-muted)",
};
const LABEL: CSSProperties = { color: "var(--ss-color-muted)" };
const VALUE: CSSProperties = {
  fontWeight: "var(--ss-type-admin-label-weight)",
  textAlign: "right",
};
// The board's status badge is an inline box that does not make its row taller; the library badge is a flex box that
// would, so the status value keeps the height of one line of the row's text.
const STATUS_VALUE: CSSProperties = {
  ...VALUE,
  display: "flex",
  alignItems: "center",
  justifyContent: "flex-end",
  height: "1lh",
};
// The message bubble: the library ChatBubble keeps a visually hidden "Sender:" in its text, which the copy check reads
// (a known library gap), so the bubble is built here from the same tokens until the harness task lands.
const BUBBLE: CSSProperties = {
  boxSizing: "content-box",
  width: "fit-content",
  maxWidth: "var(--ss-layout-admin-bubble-max-width)",
  alignSelf: "flex-end",
  padding: "var(--ss-space-10) var(--ss-space-14)",
  overflowWrap: "break-word",
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  background: "var(--ss-color-accent-tint)",
  border: "var(--ss-border-attention-tint)",
  borderRadius: "var(--ss-radius-bubble-right-admin)",
};
const BUBBLE_LABEL: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-micro-size)",
  fontWeight: "var(--ss-type-micro-weight)",
  color: "var(--ss-color-muted)",
};

/**
 * The list may go only when Meta has approved the message and there is someone to send it to. The button is disabled
 * otherwise; the server checks the same two things again.
 */
export function canApprove(vm: DailyListVm): boolean {
  return vm.template.status === "Approved" && vm.count > 0;
}

export type DailyListScreenProps = {
  vm: DailyListVm;
  /** The admin approved. `expectedCount` is the count they saw on the button, so a list that changed since is refused. */
  onApprove?: (expectedCount: number) => void;
  onHold?: () => void;
  /** Take one business off tomorrow's list (`DailyListRowVm.id`). */
  onRemove?: (businessId: string) => void;
  onSort?: () => void;
  onPage?: (direction: "previous" | "next") => void;
};

const TEMPLATE_STATUS = {
  Approved: {
    tone: "success",
    label: "outreach.batch.message.status.Approved",
  },
  Pending: {
    tone: "attention",
    label: "outreach.batch.message.status.Pending",
  },
  Rejected: { tone: "danger", label: "outreach.batch.message.status.Rejected" },
} as const;

function FitCell({ row }: { row: DailyListRowVm }) {
  return (
    <div style={FIT}>
      <span style={SCORE}>{row.score}</span>
      <ProgressBar
        width={70}
        value={row.score}
        label={t("outreach.batch.who.score", { score: row.score })}
        tone={row.fit === "strong" ? "accent" : "muted"}
      />
      <span style={FIT_LABEL}>
        {row.fit === "strong"
          ? t("outreach.batch.who.strong")
          : t("outreach.batch.who.possible")}
      </span>
    </div>
  );
}

/** Tomorrow's list: the numbers that matter, who gets the offer, and what they get. */
export function DailyListScreen({
  vm,
  onApprove,
  onHold,
  onRemove,
  onSort,
  onPage,
}: DailyListScreenProps) {
  // A status this screen does not know (the server may add one) shows as a neutral badge with its own words and never
  // lets the list go (canApprove wants "Approved").
  const known = Object.hasOwn(TEMPLATE_STATUS, vm.template.status)
    ? TEMPLATE_STATUS[vm.template.status]
    : undefined;
  const status = {
    tone: known?.tone ?? ("neutral" as const),
    text: known ? t(known.label) : String(vm.template.status),
  };
  const columns = [
    { key: "include", header: "" },
    { key: "business", header: t("outreach.batch.who.business") },
    { key: "area", header: t("outreach.batch.who.area") },
    { key: "fit", header: t("outreach.batch.who.fit") },
    { key: "why", header: t("outreach.batch.who.why") },
    { key: "remove", header: "", align: "right" as const },
  ];
  const rows = vm.rows.map((row) => ({
    id: row.id,
    cells: {
      include: (
        <span
          role="img"
          aria-label={t("outreach.batch.who.included", { name: row.name })}
          style={TICK}
        >
          <Icon name="check" size={14} />
        </span>
      ),
      business: (
        <>
          <span style={NAME}>{row.name}</span>
          <span style={KIND}>{row.kind}</span>
        </>
      ),
      area: row.area,
      fit: <FitCell row={row} />,
      why: row.why,
      remove: (
        <Button
          size="admin-34"
          variant="secondary"
          onClick={() => onRemove?.(row.id)}
        >
          {t("outreach.batch.who.remove")}
        </Button>
      ),
    },
  }));
  return (
    <OutreachFrame minHeight={1040}>
      <Breadcrumb
        items={[
          { label: t("shells.adminNav.items.outreach"), href: "#outreach" },
        ]}
      />
      <div style={TITLE_ROW}>
        <div style={TITLE_LEFT}>
          <PageTitle surface="admin">{t("outreach.batch.title")}</PageTitle>
          <Badge tone="attention">{t("outreach.batch.needsOk")}</Badge>
        </div>
        <div style={ACTIONS}>
          <Button
            size="admin-34"
            variant="secondary"
            onClick={() => onHold?.()}
          >
            {t("outreach.batch.hold")}
          </Button>
          <Button
            size="admin-40"
            disabled={!canApprove(vm)}
            onClick={() => onApprove?.(vm.count)}
          >
            {t("outreach.batch.approve", { count: vm.count })}
          </Button>
        </div>
      </div>
      <StatRow>
        <StatSlot>
          <StatTile
            label={t("outreach.batch.stats.businesses")}
            value={vm.count}
          />
        </StatSlot>
        <StatSlot>
          <StatTile
            label={t("outreach.batch.stats.starts")}
            value={vm.startsAt}
            caption={t("outreach.batch.stats.pace", {
              from: vm.paceMinutes.from,
              to: vm.paceMinutes.to,
            })}
          />
        </StatSlot>
        <StatSlot>
          <StatTile
            label={t("outreach.batch.stats.sender")}
            value={t("outreach.batch.stats.fromNumber", {
              number: vm.from.number,
            })}
            caption={vm.from.name}
          />
        </StatSlot>
        <StatSlot>
          <StatTile
            label={t("outreach.batch.stats.costs")}
            value={t("outreach.batch.stats.cost", { amount: vm.costRand })}
          />
        </StatSlot>
      </StatRow>
      <div style={COLUMNS}>
        <div style={{ ...COLUMN, flex: "2 1 520px" }}>
          <Card
            title={t("outreach.batch.who.title")}
            action={
              <DropdownTrigger onClick={() => onSort?.()}>
                {t("outreach.batch.who.sort")}
              </DropdownTrigger>
            }
          >
            <Table
              label={t("outreach.batch.who.label")}
              columns={columns}
              rows={rows}
            />
            <Pager page={vm.page} onPage={onPage} />
          </Card>
        </div>
        <div style={{ ...COLUMN, flex: "1 1 300px" }}>
          <Card title={t("outreach.batch.message.title")}>
            <div style={BUBBLE}>
              <span style={BUBBLE_LABEL}>
                {t("outreach.batch.message.channel")}
              </span>
              {vm.template.preview}
            </div>
            <div style={{ display: "flex", flexDirection: "column" }}>
              <HairlineRow surface="admin">
                <span style={LABEL}>
                  {t("outreach.batch.message.template")}
                </span>
                <span style={VALUE}>{vm.template.name}</span>
              </HairlineRow>
              <HairlineRow surface="admin">
                <span style={LABEL}>
                  {t("outreach.batch.message.metaStatus")}
                </span>
                <span style={STATUS_VALUE}>
                  <Badge tone={status.tone}>{status.text}</Badge>
                </span>
              </HairlineRow>
              <HairlineRow surface="admin" ruled={false}>
                <span style={LABEL}>{t("outreach.batch.message.checked")}</span>
                <span style={VALUE}>
                  {vm.checkedAgainstStopList
                    ? t("outreach.batch.message.yes")
                    : t("outreach.batch.message.no")}
                </span>
              </HairlineRow>
            </div>
          </Card>
        </div>
      </div>
    </OutreachFrame>
  );
}
