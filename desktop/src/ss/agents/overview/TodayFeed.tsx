import { t } from "@signal-story/i18n";
import {
  Badge,
  type BadgeTone,
  Button,
  Card,
  FilterChip,
  Table,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import type { FeedTab, OverviewVm } from "./OverviewScreen.vm.ts";

// The Today feed: what the agents did, with its Everything and Problems chips and the page buttons under it.

const TABS: readonly FeedTab[] = ["everything", "problems"];

const CHIPS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const PAGER: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  fontSize: "var(--ss-type-admin-meta-size)",
  color: "var(--ss-color-muted)",
};
const PAGER_BUTTONS: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-8)",
};

const TONE: Record<"danger" | "neutral" | "success", BadgeTone> = {
  danger: "danger",
  neutral: "neutral",
  success: "success",
};

// The board draws the badge as plain inline text with a tint, so it adds nothing to the line; the library badge is a box,
// so this lifts its padding off the line and the row keeps the board's height.
const BADGE_LINE: CSSProperties = {
  display: "inline-flex",
  // The badge's own padding is lifted off the line (3 above and below), so only its text sits on the baseline.
  margin: "calc(-1 * var(--ss-space-3)) 0",
};

export type TodayFeedProps = {
  feed: OverviewVm["feed"];
  /** A chip other than the open one was pressed. The open tab is `feed.tab`; it changes when the caller changes the view model. */
  onFeedTab?: (tab: FeedTab) => void;
  /** Previous or Next was pressed. The rows change when the caller sends the next page. */
  onFeedPage?: (direction: "previous" | "next") => void;
};

export function TodayFeed({ feed, onFeedTab, onFeedPage }: TodayFeedProps) {
  const chips = (
    // biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border and legend the board does not draw
    <div
      role="group"
      aria-label={t("p6.agentsOverview.feed.tabs")}
      style={CHIPS}
    >
      {TABS.map((tab) => (
        <FilterChip
          key={tab}
          label={t(`p6.agentsOverview.feed.${tab}`)}
          count={feed.counts[tab]}
          selected={feed.tab === tab}
          onChange={() => {
            if (feed.tab !== tab) onFeedTab?.(tab);
          }}
        />
      ))}
    </div>
  );
  return (
    <Card title={t("p6.agentsOverview.feed.title")} action={chips}>
      <Table
        label={t("p6.agentsOverview.feed.label")}
        columns={[
          { key: "time", header: t("p6.agentsOverview.feed.time") },
          { key: "agent", header: t("p6.agentsOverview.feed.agent") },
          {
            key: "what",
            header: t("p6.agentsOverview.feed.what"),
            hideHeader: true,
          },
          { key: "text", header: t("p6.agentsOverview.feed.happened") },
        ]}
        rows={feed.rows.map((row) => ({
          id: row.id,
          cells: {
            time: row.time,
            agent: row.agent,
            what: (
              <span style={BADGE_LINE}>
                <Badge tone={TONE[row.tone]}>{row.what}</Badge>
              </span>
            ),
            text: row.text,
          },
        }))}
      />
      <div style={PAGER}>
        <span>
          {t("p6.agentsOverview.feed.range", {
            from: feed.range.from,
            to: feed.range.to,
            total: feed.range.total,
          })}
        </span>
        <div style={PAGER_BUTTONS}>
          <Button
            size="admin-34"
            variant="secondary"
            onClick={() => onFeedPage?.("previous")}
          >
            {t("p6.agentsOverview.feed.previous")}
          </Button>
          <Button
            size="admin-34"
            variant="secondary"
            onClick={() => onFeedPage?.("next")}
          >
            {t("p6.agentsOverview.feed.next")}
          </Button>
        </div>
      </div>
    </Card>
  );
}
