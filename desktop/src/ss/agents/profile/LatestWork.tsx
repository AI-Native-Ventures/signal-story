import { t } from "@signal-story/i18n";
import { Badge, Button, Card, isPlainLeftClick, Table } from "@signal-story/ui";
import type { CSSProperties } from "react";
import { rand } from "../../screens/pipelineFormat.ts";
import { VisuallyHidden } from "../VisuallyHidden.tsx";
import type { LatestRow } from "./ProfileScreen.vm.ts";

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
  /** The agent whose work this is: the "See all" link names it and goes to its work. */
  agent: { id: string; name: string };
  rows: readonly LatestRow[];
  /** Open on a row was pressed. */
  onOpenJob?: (jobId: string) => void;
  /** See all was pressed. */
  onSeeAll?: () => void;
};

export function LatestWork({
  agent,
  rows,
  onOpenJob,
  onSeeAll,
}: LatestWorkProps) {
  return (
    <Card
      title={t("p6.agentProfile.latest.title")}
      action={
        <Button
          size="admin-34"
          variant="secondary"
          href={`#agent/${agent.id}/work`}
          onClick={(event) => {
            if (!onSeeAll || !isPlainLeftClick(event)) return;
            event.preventDefault();
            onSeeAll();
          }}
        >
          {t("p6.agentProfile.latest.seeAll")}
          <VisuallyHidden>
            {` ${t("p6.agentProfile.latest.seeAllFor", { name: agent.name })}`}
          </VisuallyHidden>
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
            result: (
              <Badge tone={row.tone} inline>
                {row.result}
              </Badge>
            ),
            took: row.took,
            cost: rand(row.costCents / 100),
            open: (
              <Button
                size="admin-34"
                variant="secondary"
                href={`#job/${row.jobId}`}
                onClick={(event) => {
                  if (!onOpenJob || !isPlainLeftClick(event)) return;
                  event.preventDefault();
                  onOpenJob(row.jobId);
                }}
              >
                {t("p6.agentProfile.latest.open")}
                <VisuallyHidden>{` ${row.business}`}</VisuallyHidden>
              </Button>
            ),
          },
        }))}
      />
    </Card>
  );
}
