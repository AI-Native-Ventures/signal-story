import { t } from "@signal-story/i18n";
import { Button, Card, Table } from "@signal-story/ui";
import type { CSSProperties } from "react";
import { InlineBadge } from "./InlineBadge.tsx";
import { type LatestRow, rands } from "./ProfileScreen.vm.ts";

// "Latest work": the last few jobs, each with its result and an Open button.

const BUSINESS: CSSProperties = {
  display: "block",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const KIND: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};

export type LatestWorkProps = {
  rows: readonly LatestRow[];
  /** Open on a row was pressed. */
  onOpenJob?: (jobId: string) => void;
  /** See all was pressed. */
  onSeeAll?: () => void;
};

export function LatestWork({ rows, onOpenJob, onSeeAll }: LatestWorkProps) {
  return (
    <Card
      title={t("p6.agentProfile.latest.title")}
      action={
        <Button
          size="admin-34"
          variant="secondary"
          onClick={() => onSeeAll?.()}
        >
          {t("p6.agentProfile.latest.seeAll")}
        </Button>
      }
    >
      <Table
        label={t("p6.agentProfile.latest.label")}
        columns={[
          { key: "when", header: t("p6.agentProfile.latest.when") },
          { key: "business", header: t("p6.agentProfile.latest.business") },
          { key: "result", header: t("p6.agentProfile.latest.result") },
          {
            key: "took",
            header: t("p6.agentProfile.latest.took"),
            align: "right",
          },
          {
            key: "cost",
            header: t("p6.agentProfile.latest.cost"),
            align: "right",
          },
          {
            key: "open",
            header: t("p6.agentProfile.latest.open"),
            align: "right",
            hideHeader: true,
          },
        ]}
        rows={rows.map((row) => ({
          id: row.id,
          cells: {
            when: row.when,
            business: (
              <>
                <span style={BUSINESS}>{row.business}</span>
                <span style={KIND}>{row.kind}</span>
              </>
            ),
            result: <InlineBadge tone={row.tone}>{row.result}</InlineBadge>,
            took: row.took,
            cost: rands(row.costCents),
            open: (
              <Button
                size="admin-34"
                variant="secondary"
                onClick={() => onOpenJob?.(row.jobId)}
              >
                {t("p6.agentProfile.latest.open")}
              </Button>
            ),
          },
        }))}
      />
    </Card>
  );
}
